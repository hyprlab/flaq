//! The gate's own state, and what it learns from the server on loopback
//! (gate_api.py): the server's key and the gate token from the data
//! directory, the listing as the admin set it up, and an app's route secret.

use std::collections::BTreeMap;
use std::net::{Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Context;
use flaq_proto::admit::Route;
use flaq_proto::codec::{b64d, spki};
use flaq_proto::id::id_of;
use flaq_proto::record::Access;
use flaq_proto::tls;
use p256::SecretKey;
use p256::pkcs8::DecodePrivateKey;
use serde::Deserialize;
use tokio::sync::watch;

use crate::config::Config;
use crate::status::ConnectState;

const KEY_FILE: &str = "server-key.pem";
const TOKEN_FILE: &str = "gate-token";
/// How often the gate asks the server how it is set up.
const FOLLOW_EVERY: Duration = Duration::from_secs(5);

/// The listing, as the admin set it up (GET /internal/gate/state).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Listing {
    pub on: bool,
    pub id: String,
    pub name: String,
    pub access: Access,
    pub hosts: Vec<String>,
    pub https: Option<String>,
    pub invite_secret: String,
    pub invite_epoch: u64,
    /// Hide my home address: the relay to send everything through.
    #[serde(default)]
    pub relay: Option<crate::relay::Setting>,
    /// The name to be listed under on each Connect, or empty for none.
    #[serde(default)]
    pub claim: String,
    /// How a Connect's operator may reach the admin, if they said.
    #[serde(default)]
    pub contact: String,
}

pub struct Gate {
    pub config: Config,
    pub key: SecretKey,
    pub id: String,
    /// The server's public key, base64url SPKI.
    pub spki: String,
    pub endpoint: quinn::Endpoint,
    /// To the server, on loopback.
    http: reqwest::Client,
    /// To Connects' HTTPS APIs.
    pub web: reqwest::Client,
    token: String,
    /// The latest listing, or none before the server first answers.
    pub listing: watch::Sender<Option<Listing>>,
    /// Addresses a Connect has reached the gate at, by the Connect that checked.
    pub verified: Mutex<BTreeMap<SocketAddr, String>>,
    /// Addresses the gate thinks may be public, to have checked.
    pub candidates: watch::Sender<Vec<SocketAddr>>,
    pub connects: Mutex<BTreeMap<String, ConnectState>>,
    pub relay: Mutex<crate::relay::State>,
    /// How the name claimed on each Connect went.
    pub names: Mutex<BTreeMap<String, crate::status::NameState>>,
    /// Bumped when the gate's way out changes, so the Connects are reached again.
    pub restart: watch::Sender<u64>,
}

/// The server makes the key and the token when it starts; the gate may start first.
async fn wait_for(path: &std::path::Path) -> anyhow::Result<String> {
    let mut waited = 0;
    loop {
        if let Ok(text) = tokio::fs::read_to_string(path).await {
            return Ok(text);
        }
        if waited == 30 {
            eprintln!("flaq-gate: waiting for the server to make {}", path.display());
        }
        waited += 1;
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Packets no larger than QUIC's least size, so they fit a relay's tunnel too.
pub fn small_packets() -> quinn::TransportConfig {
    let mut transport = quinn::TransportConfig::default();
    transport.mtu_discovery_config(None);
    transport.keep_alive_interval(Some(Duration::from_secs(15)));
    transport
}

fn bind(port: u16, server: quinn::ServerConfig) -> anyhow::Result<quinn::Endpoint> {
    let any6 = SocketAddr::from((Ipv6Addr::UNSPECIFIED, port));
    quinn::Endpoint::server(server.clone(), any6)
        .or_else(|_| quinn::Endpoint::server(server, SocketAddr::from(([0, 0, 0, 0], port))))
        .with_context(|| format!("binding UDP {port}"))
}

fn web_client(config: &Config) -> anyhow::Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(15));
    for root in &config.extra_roots {
        builder = builder.add_root_certificate(reqwest::Certificate::from_der(root)?);
    }
    Ok(builder.build()?)
}

impl Gate {
    pub async fn start(config: Config) -> anyhow::Result<Self> {
        let pem = wait_for(&config.data_dir.join(KEY_FILE)).await?;
        let key = SecretKey::from_pkcs8_pem(&pem).context("reading the server key")?;
        let token = wait_for(&config.data_dir.join(TOKEN_FILE)).await?.trim().to_owned();
        let (cert, private) = tls::certificate(&key);
        let tls = tls::server(vec![cert], private, &[flaq_proto::control::APP_ALPN]);
        let crypto = quinn::crypto::rustls::QuicServerConfig::try_from(tls).context("QUIC's TLS")?;
        let mut server = quinn::ServerConfig::with_crypto(Arc::new(crypto));
        server.transport_config(Arc::new(small_packets()));
        let endpoint = bind(config.port, server)?;
        let public = key.public_key();
        Ok(Self {
            id: id_of(&public),
            spki: spki(&public),
            key,
            endpoint,
            // A fresh connection each time: a kept one the server closed meanwhile fails.
            http: reqwest::Client::builder().timeout(Duration::from_secs(10)).pool_max_idle_per_host(0).build()?,
            web: web_client(&config)?,
            token,
            listing: watch::Sender::new(None),
            verified: Mutex::default(),
            candidates: watch::Sender::new(Vec::new()),
            connects: Mutex::default(),
            relay: Mutex::default(),
            names: Mutex::default(),
            restart: watch::Sender::new(0),
            config,
        })
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}/internal/gate{path}", self.config.upstream)
    }

    async fn ask<T: serde::de::DeserializeOwned>(&self, path: &str) -> anyhow::Result<Option<T>> {
        let resp = self.http.get(self.url(path)).header("X-Flaq-Gate", &self.token).send().await?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        Ok(Some(resp.error_for_status()?.json().await?))
    }

    /// The route secret of the app signed in as token `device`, while it and
    /// its person are active.
    pub async fn device_secret(&self, device: i64) -> Option<Vec<u8>> {
        #[derive(Deserialize)]
        struct Found {
            route_secret: String,
        }
        let found: Found = self.ask(&format!("/device/{device}")).await.ok().flatten()?;
        b64d(&found.route_secret).ok()
    }

    pub fn current(&self) -> Option<Listing> {
        self.listing.borrow().clone()
    }

    /// Whether the admin chose to hide the home's address behind a relay.
    pub fn hidden(&self) -> bool {
        self.current().is_some_and(|l| l.relay.is_some())
    }

    /// The relay's public address, while the tunnel is up.
    pub fn relayed(&self) -> Option<SocketAddr> {
        self.relay.lock().unwrap().addr
    }

    /// Whether the gate may show itself to Connects: not while it should be
    /// hidden and the relay is down, or the home's address would show.
    pub fn may_show(&self) -> bool {
        !self.hidden() || self.relayed().is_some()
    }

    /// Whether apps may punch through to the gate: not while a relay hides its address.
    pub fn punchable(&self) -> bool {
        !self.hidden()
    }

    /// The routes to give an admitted app, in the order to try them: the
    /// checked addresses, IPv6 first since no router is in the way, then
    /// punching through each Connect the gate is listed on now.
    pub fn routes(&self) -> Vec<Route> {
        if self.hidden() {
            return self.relayed().map(|addr| Route::Relay { addr: addr.to_string() }).into_iter().collect();
        }
        let verified = self.verified.lock().unwrap();
        let mut addrs: Vec<&SocketAddr> = verified.keys().collect();
        addrs.sort_by_key(|a| !a.is_ipv6());
        let mut routes: Vec<Route> = addrs.into_iter().map(|a| Route::Quic { addr: a.to_string() }).collect();
        if self.punchable() {
            let connects = self.connects.lock().unwrap();
            let listed = connects.iter().filter(|(_, s)| matches!(s, ConnectState::Listed));
            routes.extend(listed.map(|(host, _)| Route::Punch { via: host.clone() }));
        }
        routes
    }

    /// The token the gate marks the apps' requests with, as it forwards them.
    pub fn proxy_token(&self) -> &str {
        &self.token
    }
}

/// Keeps `listing` current, every few seconds.
pub async fn follow(gate: Arc<Gate>) {
    let mut warned = false;
    loop {
        match gate.ask::<Listing>("/state").await {
            Ok(Some(listing)) => {
                warned = false;
                gate.listing.send_if_modified(|now| {
                    let changed = now.as_ref() != Some(&listing);
                    *now = Some(listing);
                    changed
                });
            }
            Ok(None) | Err(_) if !warned => {
                eprintln!("flaq-gate: the server at {} doesn't answer yet", gate.config.upstream);
                warned = true;
            }
            _ => {}
        }
        tokio::time::sleep(FOLLOW_EVERY).await;
    }
}
