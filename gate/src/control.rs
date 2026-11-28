//! One control connection to each Connect the server is listed on
//! (docs/CONNECT.md#the-gate-and-connect), from the same UDP socket the apps
//! reach the gate on, so the address a Connect sees is the one apps can use.
//! Over it the gate proves it holds the server's key, keeps its record
//! fresh, has the Connect check addresses it thinks are public, and answers
//! the admission requests the Connect carries.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use flaq_proto::control::{ALPN, Message, prove};
use flaq_proto::record::{Draft, Record, make};
use flaq_proto::{tls, wire};
use serde::Deserialize;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::admission;
use crate::punch;
use crate::routes;
use crate::server::Gate;
use crate::status::ConnectState;

/// How often the record is made again, well inside its day of life.
const REFRESH: Duration = Duration::from_secs(10 * 60);
const LONGEST_WAIT: Duration = Duration::from_secs(5 * 60);

/// Keeps one task per Connect in the listing, starting and stopping them as it changes.
pub async fn supervise(gate: Arc<Gate>) {
    let (mut changes, mut restarts) = (gate.listing.subscribe(), gate.restart.subscribe());
    let mut running: HashMap<String, JoinHandle<()>> = HashMap::new();
    loop {
        let mut want = gate.current().filter(|l| l.on).map(|l| l.hosts).unwrap_or_default();
        if !gate.may_show() {
            want.clear();
        }
        running.retain(|host, task| {
            let keep = want.contains(host);
            if !keep {
                task.abort();
                gate.connects.lock().unwrap().remove(host);
                gate.verified.lock().unwrap().retain(|_, by| by != host);
            }
            keep
        });
        for host in want {
            running.entry(host.clone()).or_insert_with(|| tokio::spawn(keep_listed(gate.clone(), host)));
        }
        tokio::select! {
            changed = changes.changed() => if changed.is_err() { return },
            _ = restarts.changed() => {
                // A new way out: every Connect is reached again over it.
                for (host, task) in running.drain() {
                    task.abort();
                    gate.connects.lock().unwrap().remove(&host);
                }
            }
        }
    }
}

fn set(gate: &Gate, host: &str, state: ConnectState) {
    gate.connects.lock().unwrap().insert(host.to_owned(), state);
}

async fn keep_listed(gate: Arc<Gate>, host: String) {
    let mut wait = Duration::from_secs(2);
    loop {
        set(&gate, &host, ConnectState::Connecting);
        let began = Instant::now();
        let error = match session(&gate, &host).await {
            Ok(()) => "The connection closed.".to_owned(),
            Err(err) => format!("{err:#}"),
        };
        gate.verified.lock().unwrap().retain(|_, by| *by != host);
        set(&gate, &host, ConnectState::Failed { error });
        if began.elapsed() > Duration::from_secs(60) {
            wait = Duration::from_secs(2);
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

/// The host's name without a port, as the control proof names it.
pub fn name_of(host: &str) -> &str {
    host.rsplit_once(':').filter(|(_, p)| p.parse::<u16>().is_ok()).map_or(host, |(name, _)| name)
}

async fn quic_port(gate: &Gate, host: &str) -> anyhow::Result<u16> {
    #[derive(Deserialize)]
    struct WellKnown {
        kind: String,
        quic_port: u16,
    }
    let url = format!("https://{host}/.well-known/flaq");
    let known: WellKnown = gate.web.get(&url).send().await?.error_for_status()?.json().await?;
    if known.kind != "connect" {
        bail!("{host} isn't a Flaq Connect");
    }
    Ok(known.quic_port)
}

fn record(gate: &Gate) -> Option<Record> {
    let listing = gate.current()?;
    let now = chrono::Utc::now();
    let draft = Draft {
        seq: now.timestamp() as u64,
        name: &listing.name,
        access: listing.access,
        https: listing.https.as_deref(),
        connect: &listing.hosts,
    };
    Some(make(&gate.key, &draft, now, chrono::Duration::hours(24)))
}

async fn send(stream: &mut quinn::SendStream, message: &Message) -> anyhow::Result<()> {
    wire::send(stream, message).await.context("writing to the Connect")
}

async fn receive(stream: &mut quinn::RecvStream) -> anyhow::Result<Message> {
    wire::receive(stream).await.context("the Connect closed the connection")
}

/// Says who the gate is and proves it; the address the Connect sees it from.
async fn introduce(
    gate: &Gate,
    name: &str,
    tx: &mut quinn::SendStream,
    rx: &mut quinn::RecvStream,
) -> anyhow::Result<String> {
    send(tx, &Message::Hello { id: gate.id.clone(), key: gate.spki.clone() }).await?;
    let Message::Challenge { nonce } = receive(rx).await? else { bail!("the Connect sent no challenge") };
    send(tx, &Message::Proof { sig: prove(&gate.key, name, &nonce)? }).await?;
    match receive(rx).await? {
        Message::Observed { addr } => Ok(addr),
        Message::Error { error } => bail!("{error}"),
        _ => bail!("the Connect answered out of turn"),
    }
}

async fn session(gate: &Arc<Gate>, host: &str) -> anyhow::Result<()> {
    let name = name_of(host);
    let port = quic_port(gate, host).await.with_context(|| format!("asking {host} for its QUIC port"))?;
    let addr = tokio::net::lookup_host((name, port)).await?.next().context("no address for the Connect")?;
    let crypto = quinn::crypto::rustls::QuicClientConfig::try_from(tls::web_client(&gate.config.extra_roots, ALPN))?;
    let mut config = quinn::ClientConfig::new(Arc::new(crypto));
    // Small packets, and often enough that the router keeps the way back open.
    config.transport_config(Arc::new(crate::server::small_packets()));
    let conn = gate.endpoint.connect_with(config, addr, name)?.await.context("reaching the Connect over QUIC")?;
    let (mut tx, mut rx) = conn.open_bi().await?;
    let observed = introduce(gate, name, &mut tx, &mut rx).await?;
    if let Ok(seen) = observed.parse::<SocketAddr>() {
        routes::observed(gate, seen);
    }
    set(gate, host, ConnectState::Listed);

    let (out, mut outbox) = mpsc::channel::<Message>(64);
    let writer = tokio::spawn(async move {
        while let Some(m) = outbox.recv().await {
            if send(&mut tx, &m).await.is_err() {
                return;
            }
        }
    });
    let (inbox_tx, mut inbox) = mpsc::channel::<anyhow::Result<Message>>(64);
    let reader = tokio::spawn(async move {
        loop {
            let got = receive(&mut rx).await;
            let end = got.is_err();
            if inbox_tx.send(got).await.is_err() || end {
                return;
            }
        }
    });
    let result = converse(gate, host, &out, &mut inbox).await;
    writer.abort();
    reader.abort();
    result
}

/// The name the admin chose on this Connect, or none: sent whenever the
/// listing changes, since claiming the same name again changes nothing.
async fn claim(gate: &Gate, out: &mpsc::Sender<Message>) -> anyhow::Result<()> {
    let Some(listing) = gate.current() else { return Ok(()) };
    out.send(Message::Claim { name: listing.claim, contact: listing.contact }).await?;
    Ok(())
}

async fn probe_all(gate: &Gate, out: &mpsc::Sender<Message>) {
    let candidates = gate.candidates.borrow().clone();
    for addr in candidates {
        let _ = out.send(Message::Probe { addr: addr.to_string() }).await;
    }
}

async fn converse(
    gate: &Arc<Gate>,
    host: &str,
    out: &mpsc::Sender<Message>,
    inbox: &mut mpsc::Receiver<anyhow::Result<Message>>,
) -> anyhow::Result<()> {
    let mut listing = gate.listing.subscribe();
    let mut candidates = gate.candidates.subscribe();
    let mut refresh = tokio::time::interval(REFRESH);
    probe_all(gate, out).await;
    claim(gate, out).await?;
    loop {
        tokio::select! {
            got = inbox.recv() => match got.context("the Connect went away")?? {
                Message::Admit { reference, request } => {
                    let (gate, out, via) = (gate.clone(), out.clone(), host.to_owned());
                    tokio::spawn(async move {
                        let answer = admission::answer(&gate, &via, &request).await;
                        let _ = out.send(Message::Admitted { reference, answer }).await;
                    });
                }
                Message::ProbeResult { addr, ok } => routes::checked(gate, host, &addr, ok),
                Message::Punch { reference, addr, ticket } => {
                    let ok = punch::valid(&ticket) && gate.punchable();
                    if let (true, Ok(to)) = (ok, addr.parse()) {
                        punch::open_to(gate.clone(), to);
                    }
                    out.send(Message::Punched { reference, ok }).await?;
                }
                Message::Claimed { name, ok, error } => {
                    gate.names.lock().unwrap().insert(host.to_owned(), crate::status::NameState { name, ok, error });
                }
                Message::Error { error } => eprintln!("flaq-gate: {host}: {error}"),
                _ => {}
            },
            _ = candidates.changed() => probe_all(gate, out).await,
            _ = listing.changed() => {
                if let Some(r) = record(gate) {
                    out.send(Message::Record { record: r }).await?;
                }
                claim(gate, out).await?;
            }
            _ = refresh.tick() => if let Some(r) = record(gate) { out.send(Message::Record { record: r }).await? },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::name_of;

    #[test]
    fn a_hosts_name_is_without_its_port() {
        assert_eq!(name_of("connect.example"), "connect.example");
        assert_eq!(name_of("localhost:8443"), "localhost");
    }
}
