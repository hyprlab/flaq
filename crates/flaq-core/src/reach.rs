//! Reaching a server through Flaq Connect (docs/CONNECT.md#the-apps-order).
//!
//! An account added by a Connect address keeps that address as its name,
//! and how to find the server as a [`Via`]: the Connect, the server's id and
//! pinned key, and the secret that admits this app. The API client talks to
//! a bridge on loopback instead of the server, so everything above it is the
//! same as for a server with its own domain: each connection the client
//! opens to the bridge becomes one QUIC stream to the server, over a
//! connection the bridge makes on first use and again whenever it drops:
//! the record checked against the pinned key, admission asked for, and the
//! routes it returns raced. When the server can't be reached, the bridge
//! answers the client with the reason, as the server's own errors read.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use flaq_proto::admit::{Answer, Route, Sealed, Secret, ask};
use flaq_proto::codec::b64d;
use flaq_proto::control::APP_ALPN;
use flaq_proto::record::{Expect, Record, open};
use flaq_proto::tls;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// How a saved account finds its server.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Via {
    /// The Connect it was added through, by host (and port, if not 443).
    pub connect: String,
    pub id: String,
    /// The server's key, base64url SPKI: pinned.
    pub key: String,
    /// The server's name, from its record, for what the bridge says.
    #[serde(default)]
    pub name: String,
    /// The invite secret it was added with, until it signs in.
    #[serde(default)]
    pub invite: Option<String>,
    /// This app's token id and route secret, once signed in.
    #[serde(default)]
    pub device: Option<(i64, String)>,
}

const STAGGER: Duration = Duration::from_millis(250);
/// How long to listen for the server on this network.
const LOOK_NEARBY: Duration = Duration::from_millis(1200);
const DIAL_WITHIN: Duration = Duration::from_secs(8);

/// Bridges run on a runtime of their own, so they live as long as the app.
static RUNTIME: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("a runtime")
});

/// A bridge: its loopback address, and its link to the server.
type Bridge = (String, Arc<Link>);

/// The bridges made so far, by server id.
static BRIDGES: LazyLock<Mutex<HashMap<String, Bridge>>> = LazyLock::new(Mutex::default);

/// The address an account added through `via` is known by.
pub fn label(via: &Via) -> String {
    format!("https://{}/s/{}", via.connect, via.id)
}

fn by_label(label: &str) -> Option<Bridge> {
    let bridges = BRIDGES.lock().unwrap();
    bridges.values().find(|(_, link)| self::label(&link.via.lock().unwrap()) == label).cloned()
}

/// Where requests for the account known as `label` go, if it has a bridge.
pub fn base_for(label: &str) -> Option<String> {
    by_label(label).map(|(url, _)| url)
}

/// Signed in: the app is admitted by its own route secret from now on, and
/// the invite secret is forgotten. What to save.
pub fn signed_in(label: &str, device: i64, route_secret: String) -> Option<Via> {
    let (_, link) = by_label(label)?;
    let mut via = link.via.lock().unwrap();
    (via.device, via.invite) = (Some((device, route_secret)), None);
    Some(via.clone())
}

/// For Connects' HTTPS APIs.
fn web() -> reqwest::Client {
    crate::api::extra_roots(reqwest::Client::builder().timeout(Duration::from_secs(15)))
        .build()
        .expect("the HTTP client builds")
}

struct Link {
    via: Mutex<Via>,
    conn: tokio::sync::Mutex<Option<quinn::Connection>>,
    endpoint: quinn::Endpoint,
    web: reqwest::Client,
}

/// The loopback address the API client uses for the server `via` leads to.
/// Made once per server; a later call brings in any secret it has, keeping
/// the ones it lacks.
pub fn bridge(via: &Via) -> std::io::Result<String> {
    let mut bridges = BRIDGES.lock().unwrap();
    if let Some((url, link)) = bridges.get(&via.id) {
        let mut held = link.via.lock().unwrap();
        let (device, invite) = (via.device.clone().or(held.device.take()), via.invite.clone().or(held.invite.take()));
        *held = Via { device, invite, ..via.clone() };
        return Ok(url.clone());
    }
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let url = format!("http://{}", listener.local_addr()?);
    let _guard = RUNTIME.enter();
    let endpoint = quinn::Endpoint::client((std::net::Ipv6Addr::UNSPECIFIED, 0).into())
        .or_else(|_| quinn::Endpoint::client((std::net::Ipv4Addr::UNSPECIFIED, 0).into()))?;
    let link = Arc::new(Link { via: Mutex::new(via.clone()), conn: Default::default(), endpoint, web: web() });
    let listener = TcpListener::from_std(listener)?;
    RUNTIME.spawn(accept(listener, link.clone()));
    bridges.insert(via.id.clone(), (url.clone(), link));
    Ok(url)
}

async fn accept(listener: TcpListener, link: Arc<Link>) {
    while let Ok((tcp, _)) = listener.accept().await {
        let link = link.clone();
        tokio::spawn(async move { carry(&link, tcp).await });
    }
}

/// An answer for the API client when the server can't be reached.
fn unreachable(why: &str) -> Vec<u8> {
    let body = serde_json::json!({ "error": why }).to_string();
    format!(
        "HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

async fn carry(link: &Link, mut tcp: TcpStream) {
    let conn = match link.connection().await {
        Ok(conn) => conn,
        Err(why) => {
            let _ = tcp.write_all(&unreachable(&why)).await;
            return;
        }
    };
    let Ok((mut send, mut recv)) = conn.open_bi().await else {
        *link.conn.lock().await = None;
        let _ = tcp.write_all(&unreachable("The connection to the server dropped. Try again.")).await;
        return;
    };
    let (mut down, mut up) = tcp.into_split();
    let to_server = async {
        let mut chunk = vec![0u8; 16 * 1024];
        while let Ok(n) = down.read(&mut chunk).await {
            if n == 0 || send.write_all(&chunk[..n]).await.is_err() {
                break;
            }
        }
        let _ = send.finish();
    };
    let to_app = async {
        let _ = tokio::io::copy(&mut recv, &mut up).await;
        let _ = up.shutdown().await;
    };
    tokio::join!(to_server, to_app);
}

#[derive(Deserialize)]
struct Refusal {
    #[serde(default)]
    error: String,
    #[serde(default)]
    offline: bool,
}

impl Link {
    /// The connection to the server, made now if there is none.
    async fn connection(&self) -> Result<quinn::Connection, String> {
        let mut held = self.conn.lock().await;
        if let Some(conn) = held.as_ref().filter(|c| c.close_reason().is_none()) {
            return Ok(conn.clone());
        }
        let conn = self.reach().await?;
        *held = Some(conn.clone());
        Ok(conn)
    }

    fn name(&self) -> String {
        let name = self.via.lock().unwrap().name.clone();
        if name.is_empty() { "The server".into() } else { name }
    }

    async fn reach(&self) -> Result<quinn::Connection, String> {
        let id = self.via.lock().unwrap().id.clone();
        let (mut addrs, admitted) = tokio::join!(nearby(id), self.admitted());
        match admitted {
            Ok(answer) => addrs.extend(answer.routes.iter().filter_map(|r| match r {
                Route::Quic { addr } | Route::Relay { addr } => addr.parse::<SocketAddr>().ok(),
                Route::Punch { .. } => None,
            })),
            // On the same network the server is reached without the Connect.
            Err(why) if addrs.is_empty() => return Err(why),
            Err(_) => {}
        }
        if addrs.is_empty() {
            return Err(format!("Can't reach {} from this network.", self.name()));
        }
        self.race(&addrs).await.ok_or_else(|| format!("Can't reach {} from this network.", self.name()))
    }

    /// Asks the Connect to carry an admission request, and opens the answer.
    async fn admitted(&self) -> Result<Answer, String> {
        let via = self.via.lock().unwrap().clone();
        let invite = via.invite.as_deref().and_then(|k| b64d(k).ok());
        let device = via.device.as_ref().and_then(|(id, s)| Some((*id, b64d(s).ok()?)));
        let secret = match (&device, &invite) {
            (Some((id, s)), _) => Secret::Device(*id, s),
            (None, Some(k)) => Secret::Invite(k),
            (None, None) => Secret::Public,
        };
        let pending = ask(&via.id, &secret);
        let url = format!("https://{}/v1/servers/{}/admit", via.connect, via.id);
        let sent = self.web.post(&url).json(pending.request()).send().await;
        let resp = sent.map_err(|_| format!("Can't reach {} to find {}.", via.connect, self.name()))?;
        if !resp.status().is_success() {
            let refusal: Refusal = resp.json().await.unwrap_or(Refusal { error: String::new(), offline: false });
            return Err(if refusal.offline {
                format!("{} is offline.", self.name())
            } else if refusal.error.is_empty() {
                format!("{} didn't let this app in.", self.name())
            } else {
                refusal.error
            });
        }
        let sealed: Sealed = resp.json().await.map_err(|_| "The Connect's answer was malformed.".to_owned())?;
        pending.open(&via.key, &sealed).map_err(|_| "The answer didn't come from the server.".to_owned())
    }

    /// The first route to complete a handshake with the pinned key, trying
    /// them a moment apart.
    async fn race(&self, addrs: &[SocketAddr]) -> Option<quinn::Connection> {
        let spki = b64d(&self.via.lock().unwrap().key).ok()?;
        let crypto = quinn::crypto::rustls::QuicClientConfig::try_from(tls::pinned_client(spki, APP_ALPN)).ok()?;
        let mut config = quinn::ClientConfig::new(Arc::new(crypto));
        let mut transport = quinn::TransportConfig::default();
        transport.keep_alive_interval(Some(Duration::from_secs(15)));
        config.transport_config(Arc::new(transport));
        let mut tries = tokio::task::JoinSet::new();
        for (n, addr) in addrs.iter().enumerate() {
            let (endpoint, config, addr) = (self.endpoint.clone(), config.clone(), *addr);
            tries.spawn(async move {
                tokio::time::sleep(STAGGER * n as u32).await;
                let connecting = endpoint.connect_with(config, addr, "flaq").ok()?;
                tokio::time::timeout(DIAL_WITHIN, connecting).await.ok()?.ok()
            });
        }
        while let Some(done) = tries.join_next().await {
            if let Ok(Some(conn)) = done {
                return Some(conn);
            }
        }
        None
    }
}

/// The server, on this network: its gate announces itself by mDNS with its
/// id (docs/CONNECT.md#routes). Anyone on the network could answer, so this
/// is only where to try: the handshake proves the key.
async fn nearby(id: String) -> Vec<SocketAddr> {
    let looked = tokio::task::spawn_blocking(move || {
        let Ok(daemon) = mdns_sd::ServiceDaemon::new() else { return Vec::new() };
        let Ok(events) = daemon.browse("_flaq._udp.local.") else { return Vec::new() };
        let until = std::time::Instant::now() + LOOK_NEARBY;
        let mut found = Vec::new();
        while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
            match events.recv_timeout(left) {
                Ok(mdns_sd::ServiceEvent::ServiceResolved(s))
                    if s.get_property("id").map(|p| p.val_str()) == Some(&id) =>
                {
                    let ips = s.get_addresses().iter().map(|ip| ip.to_ip_addr());
                    found.extend(ips.filter(|ip| ip.is_ipv4()).map(|ip| SocketAddr::new(ip, s.get_port())));
                    break;
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        let _ = daemon.shutdown();
        found
    });
    looked.await.unwrap_or_default()
}

/// What a Connect address names: (the Connect's host, the server id, the
/// invite secret), from `https://connect.example/s/<id>#k=<secret>`.
pub fn parse_invite(origin: &str, path: &str, fragment: Option<&str>) -> Option<(String, String, Option<String>)> {
    let host = origin.strip_prefix("https://")?.trim_end_matches('/').to_owned();
    let id = path.trim_matches('/').strip_prefix("s/")?.to_owned();
    if !flaq_proto::id::looks_like_id(&id) {
        return None;
    }
    let secret = fragment.and_then(|f| f.split('&').find_map(|p| p.strip_prefix("k=")).map(str::to_owned));
    Some((host, id, secret))
}

/// A server's record from a Connect, checked: it must be the id asked for.
pub async fn record(connect: &str, id: &str) -> Result<flaq_proto::record::Body, String> {
    let url = format!("https://{connect}/v1/servers/{id}");
    let fetched = web().get(&url).send().await.map_err(|_| format!("Can't reach {connect}."))?;
    if fetched.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(format!("{connect} doesn't list that server."));
    }
    let record: Record = fetched.json().await.map_err(|_| format!("{connect} answered with something else."))?;
    open(&record, &Expect { id: Some(id), seq: 0 }, chrono::Utc::now())
        .map_err(|_| "The server's record doesn't check out, so it can't be trusted.".to_owned())
}

/// Starts finding the server an invite link names: its checked record and
/// a bridge to it, admitted with the invite secret.
pub async fn join(origin: &str, path: &str, fragment: Option<&str>) -> Result<Via, String> {
    let (connect, id, invite) =
        parse_invite(origin, path, fragment).ok_or("That isn't an invite link: it should end in /s/ and an id.")?;
    let body = record(&connect, &id).await?;
    let via = Via { connect, id, key: body.key, name: body.name, invite, device: None };
    bridge(&via).map_err(|e| format!("Couldn't open a local connection: {e}"))?;
    Ok(via)
}

/// What an address someone typed leads to: the address the account will be
/// known by, and the server's name and whether it takes new accounts. A
/// Connect's invite link is followed to its server, through a bridge.
pub async fn find(typed: &str) -> crate::api::ApiResult<(String, crate::models::ServerInfo)> {
    use crate::api::{ApiError, Client, probe};
    use crate::models::WellKnown;
    let probed = probe(typed).await?;
    let label = match probed.answer {
        WellKnown::Server(info) => return Ok((probed.origin, info)),
        WellKnown::Connect { .. } => {
            label(&join(&probed.origin, &probed.path, probed.fragment.as_deref()).await.map_err(ApiError::new)?)
        }
    };
    match Client::new(&label, None).get::<WellKnown>("/.well-known/flaq").await? {
        WellKnown::Server(info) => Ok((label, info)),
        WellKnown::Connect { .. } => Err(ApiError::new("That invite led to another Connect, not a Flaq server.")),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_invite;

    #[test]
    fn an_invite_link_names_its_connect_server_and_secret() {
        let id = "q3k7m2abcdefghijklmnopqrst";
        let found = parse_invite("https://connect.example", &format!("/s/{id}"), Some("k=c2VjcmV0")).unwrap();
        assert_eq!(found, ("connect.example".into(), id.into(), Some("c2VjcmV0".into())));
        assert!(parse_invite("https://connect.example", "/ana", None).is_none(), "names come later");
        assert!(parse_invite("http://connect.example", &format!("/s/{id}"), None).is_none());
    }
}
