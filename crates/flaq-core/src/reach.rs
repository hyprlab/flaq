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
use flaq_proto::control::{APP_ALPN, Message, PUNCH_ALPN};
use flaq_proto::record::{Expect, Record, open};
use flaq_proto::{tls, wire};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Flaq's own Connect, which every app knows.
/// Flaq Connect and Flaq Relay are paused (docs/CONNECT.md): the app offers
/// no Flaq accounts, finds no server by its name and follows no Connect
/// invite link. Their code stays, built and tested, for when they return;
/// servers reached through a Connect before keep working.
pub const CONNECT: bool = false;

pub const DEFAULT_CONNECT: &str = "connect.flaq.dev";
/// The domain in the handles of Flaq accounts made there (CONNECT_HANDLE_DOMAIN).
pub const DEFAULT_HOME: &str = "flaq.dev";

/// The Connects to look a typed name up on: the built-in one, then the
/// ones added in the app's settings.
pub fn connects(added: &[String]) -> Vec<String> {
    let mut all = vec![DEFAULT_CONNECT.to_owned()];
    all.extend(added.iter().filter(|c| c.as_str() != DEFAULT_CONNECT).cloned());
    all
}

/// Whether `host` is a Flaq Connect, by its `/.well-known/flaq`.
pub async fn check_connect(host: &str) -> Result<(), String> {
    let known = web().get(format!("https://{host}/.well-known/flaq")).send().await;
    let known = known.map_err(|_| cant_reach(host))?;
    let not_connect = || tr!("{host} is not a Flaq Connect.", host = host);
    let answer: serde_json::Value = known.json().await.map_err(|_| not_connect())?;
    if answer["kind"] == "connect" { Ok(()) } else { Err(not_connect()) }
}

fn cant_reach(host: &str) -> String {
    tr!("Cannot reach {host}.", host = host)
}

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
const LOOK_NEARBY: Duration = Duration::from_secs(5);
/// The head start direct routes get before punching through begins.
const PUNCH_AFTER: Duration = Duration::from_secs(1);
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
    crate::api::client_builder().timeout(Duration::from_secs(15)).build().expect("the HTTP client builds")
}

/// Which way the connection to a server went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Won {
    /// Found on this network by mDNS.
    Lan,
    /// A public address the server's Connect checked.
    Direct,
    /// Punched through both routers.
    Punch,
    /// Through the server's relay.
    Relay,
}

/// How the bridge for the account known as `label` last reached its server.
pub fn won(label: &str) -> Option<Won> {
    *by_label(label)?.1.won.lock().unwrap()
}

struct Link {
    won: Mutex<Option<Won>>,
    via: Mutex<Via>,
    conn: tokio::sync::Mutex<Option<quinn::Connection>>,
    endpoint: quinn::Endpoint,
    web: reqwest::Client,
}

/// Why `bridge` failed, for a person.
pub(crate) fn no_local_connection(err: &std::io::Error) -> String {
    tr!("Could not open a local connection: {err}", err = err)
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
    let link = Arc::new(Link {
        won: Mutex::default(),
        via: Mutex::new(via.clone()),
        conn: Default::default(),
        endpoint,
        web: web(),
    });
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
        let _ = tcp.write_all(&unreachable(&tr!("The connection to the server dropped. Try again."))).await;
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
        if name.is_empty() { tr!("The server") } else { name }
    }

    async fn reach(&self) -> Result<quinn::Connection, String> {
        let config = self.dial_config().ok_or_else(|| tr!("The server's key could not be read."))?;
        let mut dials = tokio::task::JoinSet::new();
        // On this network the server answers mDNS, Connect or no Connect;
        // what it finds is dialed the moment it is found.
        let (id, endpoint, lan_config) = (self.via.lock().unwrap().id.clone(), self.endpoint.clone(), config.clone());
        dials.spawn(async move {
            let found = nearby(id).await;
            note(format!("nearby: {found:?}"));
            let addr = *found.first()?;
            dial(endpoint, lan_config, addr, Won::Lan, Duration::ZERO).await
        });
        let admitted = self.admitted().await;
        note(format!("admitted: {:?}", admitted.as_ref().map(|a| &a.routes)));
        let routes = admitted.as_ref().map(|a| a.routes.clone()).unwrap_or_default();
        let direct = routes.iter().filter_map(|r| match r {
            Route::Quic { addr } => Some((addr.parse().ok()?, Won::Direct)),
            Route::Relay { addr } => Some((addr.parse().ok()?, Won::Relay)),
            Route::Punch { .. } => None,
        });
        for (n, (addr, won)) in direct.enumerate() {
            dials.spawn(dial(self.endpoint.clone(), config.clone(), addr, won, STAGGER * n as u32));
        }
        let direct_too = !dials.is_empty();
        let dialed = async {
            while let Some(done) = dials.join_next().await {
                if let Ok(Some(found)) = done {
                    return Some(found);
                }
            }
            None
        };
        // Punching starts a moment later, unless there is nothing else to try.
        let ticket = admitted.as_ref().ok().and_then(|a| a.ticket.clone()).unwrap_or_default();
        let punched = async {
            if direct_too {
                tokio::time::sleep(PUNCH_AFTER).await;
            }
            for via in routes.iter().filter_map(|r| if let Route::Punch { via } = r { Some(via) } else { None }) {
                if let Some(conn) = self.punch(via, &ticket).await {
                    return Some((conn, Won::Punch));
                }
            }
            None
        };
        if let Some((conn, won)) = first_of(dialed, punched).await {
            *self.won.lock().unwrap() = Some(won);
            return Ok(conn);
        }
        Err(admitted.err().unwrap_or_else(|| tr!("Cannot reach {name} from this network.", name = self.name())))
    }

    /// For the server's own key, and nothing else.
    fn dial_config(&self) -> Option<quinn::ClientConfig> {
        let spki = b64d(&self.via.lock().unwrap().key).ok()?;
        let crypto = quinn::crypto::rustls::QuicClientConfig::try_from(tls::pinned_client(spki, APP_ALPN)).ok()?;
        let mut config = quinn::ClientConfig::new(Arc::new(crypto));
        let mut transport = quinn::TransportConfig::default();
        transport.keep_alive_interval(Some(Duration::from_secs(15)));
        config.transport_config(Arc::new(transport));
        Some(config)
    }

    /// Asks Connect `via`, from the socket the server is reached from, to
    /// tell the server's gate to send this way, then dials the address it
    /// gives: both routers let the other side's packets in.
    async fn punch(&self, via: &str, ticket: &str) -> Option<quinn::Connection> {
        let go = self.punch_ask(via, ticket).await;
        note(format!("punch through {via}: {go:?}"));
        dial(self.endpoint.clone(), self.dial_config()?, go.ok()?, Won::Punch, Duration::ZERO).await.map(|(c, _)| c)
    }

    /// The server's outside address, from Connect `via`, which has told the
    /// gate to send toward the address this app reaches it from.
    async fn punch_ask(&self, via: &str, ticket: &str) -> Result<SocketAddr, String> {
        let id = self.via.lock().unwrap().id.clone();
        let known = self.web.get(format!("https://{via}/.well-known/flaq")).send().await;
        let known = known.map_err(|e| e.to_string())?.json::<serde_json::Value>().await.map_err(|e| e.to_string())?;
        let port = known["quic_port"].as_u64().and_then(|p| u16::try_from(p).ok()).ok_or("no QUIC port")?;
        let name = via.rsplit_once(':').filter(|(_, p)| p.parse::<u16>().is_ok()).map_or(via, |(n, _)| n);
        let at = tokio::net::lookup_host((name, port)).await.ok().and_then(|mut a| a.next()).ok_or("no address")?;
        let crypto = tls::web_client(&tls::extra_roots(), PUNCH_ALPN);
        let crypto = quinn::crypto::rustls::QuicClientConfig::try_from(crypto).map_err(|e| e.to_string())?;
        let connecting = self.endpoint.connect_with(quinn::ClientConfig::new(Arc::new(crypto)), at, name);
        let connecting = connecting.map_err(|e| e.to_string())?;
        let conn = tokio::time::timeout(DIAL_WITHIN, connecting).await.map_err(|_| "timed out")?;
        let conn = conn.map_err(|e| e.to_string())?;
        let (mut tx, mut rx) = conn.open_bi().await.map_err(|e| e.to_string())?;
        wire::send(&mut tx, &Message::PunchAsk { id, ticket: ticket.to_owned() }).await.map_err(|e| e.to_string())?;
        let reply = tokio::time::timeout(DIAL_WITHIN, wire::receive(&mut rx)).await.map_err(|_| "no answer")?;
        conn.close(0u32.into(), b"thanks");
        match reply.map_err(|e| e.to_string())? {
            Message::PunchGo { addr } => addr.parse().map_err(|_| "a malformed address".into()),
            Message::Error { error } => Err(error),
            _ => Err("an answer out of turn".into()),
        }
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
        let open_door = matches!(secret, Secret::Public);
        let pending = ask(&via.id, &secret);
        let url = format!("https://{}/v1/servers/{}/admit", via.connect, via.id);
        let sent = self.web.post(&url).json(pending.request()).send().await;
        let resp =
            sent.map_err(|_| tr!("Cannot reach {connect} to find {name}.", connect = via.connect, name = self.name()))?;
        if !resp.status().is_success() {
            let refusal: Refusal = resp.json().await.unwrap_or(Refusal { error: String::new(), offline: false });
            return Err(if refusal.offline {
                tr!("{name} is offline.", name = self.name())
            } else if open_door {
                tr!("{name} takes people by invite only. Ask its admin for an invite link.", name = self.name())
            } else if refusal.error.is_empty() {
                tr!("{name} did not let this app in.", name = self.name())
            } else {
                refusal.error
            });
        }
        let sealed: Sealed = resp.json().await.map_err(|_| tr!("The Connect's answer could not be read."))?;
        pending.open(&via.key, &sealed).map_err(|_| tr!("The answer did not come from the server."))
    }
}

/// The first of two searches to find something, or none when neither does.
async fn first_of<T>(a: impl Future<Output = Option<T>>, b: impl Future<Output = Option<T>>) -> Option<T> {
    tokio::pin!(a, b);
    let (mut a_done, mut b_done) = (false, false);
    while !(a_done && b_done) {
        tokio::select! {
            found = &mut a, if !a_done => match found { Some(t) => return Some(t), None => a_done = true },
            found = &mut b, if !b_done => match found { Some(t) => return Some(t), None => b_done = true },
        }
    }
    None
}

/// A handshake with the server at `addr`, after `wait`.
async fn dial(
    endpoint: quinn::Endpoint,
    config: quinn::ClientConfig,
    addr: SocketAddr,
    won: Won,
    wait: Duration,
) -> Option<(quinn::Connection, Won)> {
    tokio::time::sleep(wait).await;
    let connecting = endpoint.connect_with(config, addr, "flaq").ok()?;
    Some((tokio::time::timeout(DIAL_WITHIN, connecting).await.ok()?.ok()?, won))
}

/// With FLAQ_DEBUG set, says on standard error how a server is being reached.
fn note(what: String) {
    if std::env::var_os("FLAQ_DEBUG").is_some() {
        eprintln!("flaq-core: {what}");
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
                    // An answer over IPv6 may name only a link-local address: wait for one over IPv4.
                    if !found.is_empty() {
                        break;
                    }
                }
                Ok(other) => note(format!("mdns: {other:?}")),
                Err(_) => break,
            }
        }
        let _ = daemon.shutdown();
        found
    });
    looked.await.unwrap_or_default()
}

/// How a Connect address names its server.
#[derive(Debug, PartialEq, Eq)]
pub enum Named {
    /// `/s/<id>`
    Id(String),
    /// `/<name>`, listed on that Connect (docs/CONNECT.md#names).
    Name(String),
}

/// What a Connect address names: (the Connect's host, the server, the
/// invite secret), from `https://connect.example/s/<id>#k=<secret>` or
/// `https://connect.example/<name>#k=<secret>`.
pub fn parse_invite(origin: &str, path: &str, fragment: Option<&str>) -> Option<(String, Named, Option<String>)> {
    let host = origin.strip_prefix("https://")?.trim_end_matches('/').to_owned();
    let path = path.trim_matches('/');
    let named = match path.strip_prefix("s/") {
        Some(id) if flaq_proto::id::looks_like_id(id) => Named::Id(id.to_owned()),
        None if flaq_proto::names::problem(path).is_none() => Named::Name(path.to_owned()),
        _ => return None,
    };
    let secret = fragment.and_then(|f| f.split('&').find_map(|p| p.strip_prefix("k=")).map(str::to_owned));
    Some((host, named, secret))
}

/// The server a Connect lists under `name`.
async fn named(connect: &str, name: &str) -> Result<String, String> {
    let found = web().get(format!("https://{connect}/v1/names/{name}")).send().await;
    let found = found.map_err(|_| cant_reach(connect))?;
    if found.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(tr!("No server goes by {name} on {connect}.", name = name, connect = connect));
    }
    let answer: serde_json::Value = found.json().await.map_err(|_| something_else(connect))?;
    answer["id"].as_str().map(str::to_owned).ok_or_else(|| something_else(connect))
}

fn something_else(connect: &str) -> String {
    tr!("{connect} gave an answer this app cannot read.", connect = connect)
}

/// A server's record from a Connect, checked: it must be the id asked for.
pub async fn record(connect: &str, id: &str) -> Result<flaq_proto::record::Body, String> {
    let url = format!("https://{connect}/v1/servers/{id}");
    let fetched = web().get(&url).send().await.map_err(|_| cant_reach(connect))?;
    if fetched.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(tr!("{connect} does not list that server.", connect = connect));
    }
    let record: Record = fetched.json().await.map_err(|_| something_else(connect))?;
    open(&record, &Expect { id: Some(id), seq: 0 }, chrono::Utc::now())
        .map_err(|_| tr!("The server's record does not check out, so it cannot be trusted."))
}

/// Starts finding the server an invite link names: its checked record and
/// a bridge to it, admitted with the invite secret.
pub async fn join(origin: &str, path: &str, fragment: Option<&str>) -> Result<Via, String> {
    let (connect, named_as, invite) = parse_invite(origin, path, fragment)
        .ok_or_else(|| tr!("That is not an invite link: it should end in a server's name, or /s/ and its id."))?;
    let id = match named_as {
        Named::Id(id) => id,
        Named::Name(name) => named(&connect, &name).await?,
    };
    let body = record(&connect, &id).await?;
    let via = Via { connect, id, key: body.key, name: body.name, invite, device: None };
    bridge(&via).map_err(|e| no_local_connection(&e))?;
    Ok(via)
}

/// The code in a server's own invite link, `https://chat.example.com/invite/<code>`.
fn invite_code(path: &str) -> Option<&str> {
    let code = path.trim_matches('/').strip_prefix("invite/")?;
    (!code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))).then_some(code)
}

/// Where to sign in at a home that answered from `asked`: the address it
/// gives, when its handles' domain is not its own (docs/IDENTITY.md#handles),
/// else `asked`.
fn sign_in_at(asked: &str, home: Option<&crate::models::HomeInfo>) -> String {
    let given = home.and_then(|h| h.server.as_deref()).and_then(|s| reqwest::Url::parse(s).ok());
    match given {
        Some(url) if url.scheme() == "https" && url.host_str().is_some() => url.origin().ascii_serialization(),
        _ => asked.to_owned(),
    }
}

/// What an address someone typed leads to: the address the account will be
/// known by, and the server's name and whether it takes new accounts. A
/// Connect's invite link is followed to its server, through a bridge.
/// A bare name, such as `anas-place`, is looked up on `connects` in turn.
pub async fn find(typed: &str, connects: &[String]) -> crate::api::ApiResult<(String, crate::models::ServerInfo)> {
    use crate::api::{ApiError, Client, probe};
    use crate::models::WellKnown;
    let bare = typed.trim().to_lowercase();
    if !CONNECT && !bare.contains('.') && !bare.contains("://") {
        return Err(ApiError::new(tr!("Type the server's whole address, such as chat.example.com.")));
    }
    if !bare.contains('.') && !bare.contains("://") && flaq_proto::names::problem(&bare).is_none() {
        for connect in connects {
            if named(connect, &bare).await.is_ok() {
                return Box::pin(find(&format!("https://{connect}/{bare}"), &[])).await;
            }
        }
        return Err(ApiError::new(tr!("None of your Flaq Connects lists a server called {name}.", name = bare)));
    }
    let probed = probe(typed).await?;
    let label = match probed.answer {
        WellKnown::Server(mut info) => {
            if let Some(code) = invite_code(&probed.path) {
                // The server says whether its link still works, in its own words.
                let _: serde_json::Value =
                    Client::new(&probed.origin, None).get(&format!("/api/v1/invites/{code}")).await?;
                info.invite = Some(code.to_owned());
            }
            return Ok((probed.origin, *info));
        }
        WellKnown::Connect { .. } if !CONNECT => {
            return Err(ApiError::new(tr!(
                "That address is a Flaq Connect, which this version of Flaq doesn't use. Ask for the server's own address or invite link."
            )));
        }
        // A Connect's own address, when it keeps accounts: signing in there (docs/IDENTITY.md).
        WellKnown::Connect { home: Some(home), sign_ups, .. } if probed.path.trim_matches('/').is_empty() => {
            let registration = if sign_ups { "open" } else { "closed" }.to_owned();
            let name = tr!("Flaq Connect");
            let info = crate::models::ServerInfo {
                kind: "connect".into(),
                name,
                home: Some(home),
                registration,
                ..Default::default()
            };
            return Ok((sign_in_at(&probed.origin, info.home.as_ref()), info));
        }
        WellKnown::Connect { .. } => {
            label(&join(&probed.origin, &probed.path, probed.fragment.as_deref()).await.map_err(ApiError::new)?)
        }
    };
    match Client::new(&label, None).get::<WellKnown>("/.well-known/flaq").await? {
        WellKnown::Server(info) => Ok((label, *info)),
        WellKnown::Connect { .. } => Err(ApiError::new(tr!("That invite led to another Connect, not a Flaq server."))),
    }
}

#[cfg(test)]
mod tests {
    use super::{Named, invite_code, parse_invite, sign_in_at};
    use crate::models::HomeInfo;

    #[test]
    fn a_servers_own_invite_link_gives_its_code() {
        assert_eq!(invite_code("/invite/Ab3_x-9"), Some("Ab3_x-9"));
        assert_eq!(invite_code("invite/Ab3/"), Some("Ab3"));
        for not in ["", "/invite/", "/invite/a/b", "/s/abc", "/invite/a b", "/anas-place"] {
            assert_eq!(invite_code(not), None, "{not}");
        }
    }

    #[test]
    fn a_home_whose_handles_name_another_domain_says_where_to_sign_in() {
        let at = |server: Option<&str>| HomeInfo { server: server.map(str::to_owned), ..Default::default() };
        let asked = "https://example.dev";
        assert_eq!(sign_in_at(asked, Some(&at(Some("https://connect.example.dev")))), "https://connect.example.dev");
        assert_eq!(sign_in_at(asked, Some(&at(Some("https://connect.example.dev/x")))), "https://connect.example.dev");
        assert_eq!(sign_in_at(asked, Some(&at(Some("http://connect.example.dev")))), asked, "never off https");
        assert_eq!(sign_in_at(asked, Some(&at(Some("not a url")))), asked);
        assert_eq!(sign_in_at(asked, Some(&at(None))), asked);
        assert_eq!(sign_in_at(asked, None), asked);
    }

    #[test]
    fn an_invite_link_names_its_connect_server_and_secret() {
        let id = "q3k7m2abcdefghijklmnopqrst";
        let found = parse_invite("https://connect.example", &format!("/s/{id}"), Some("k=c2VjcmV0")).unwrap();
        assert_eq!(found, ("connect.example".into(), Named::Id(id.into()), Some("c2VjcmV0".into())));
        let by_name = parse_invite("https://connect.example", "/ana", None).unwrap();
        assert_eq!(by_name, ("connect.example".into(), Named::Name("ana".into()), None));
        assert!(parse_invite("https://connect.example", "/admin", None).is_none(), "a word the Connect keeps");
        assert!(parse_invite("http://connect.example", &format!("/s/{id}"), None).is_none());
    }
}
