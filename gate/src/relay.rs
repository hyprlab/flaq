//! Hide my home address (docs/CONNECT.md#the-relay): with a relay set up,
//! the gate opens a tunnel to it and moves its own endpoint onto the tunnel,
//! so every packet to the apps and the Connects leaves from the relay's
//! public port instead of the home's. The QUIC inside still runs with the
//! server's own key; the relay forwards packets it can't read. No router
//! port is opened, and only the relay's address is given out. Turned off,
//! the endpoint goes back to its own UDP port.

use std::io;
use std::net::{Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use anyhow::{Context as _, bail};
use bytes::Bytes;
use flaq_proto::control::{Message, RELAY_ALPN};
use flaq_proto::relay::{unwrap, wrap};
use flaq_proto::{tls, wire};
use quinn::udp::{RecvMeta, Transmit};
use quinn::{AsyncUdpSocket, UdpPoller};
use serde::Deserialize;
use tokio::sync::mpsc;

use crate::routes;
use crate::server::Gate;

/// The relay the admin chose, and the access key its operator gave out.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Setting {
    pub addr: String,
    pub key: String,
}

/// How the relay is doing, for the admin console.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The public address apps reach the gate at, once the tunnel is up.
    pub addr: Option<SocketAddr>,
    pub used: u64,
    pub quota: u64,
    pub error: Option<String>,
}

/// The tunnel as a UDP socket: quinn sends and receives through it.
#[derive(Debug)]
struct Tunnel {
    conn: quinn::Connection,
    inbox: Mutex<mpsc::Receiver<(SocketAddr, Bytes)>>,
    public: SocketAddr,
}

#[derive(Debug)]
struct Writable;

impl UdpPoller for Writable {
    fn poll_writable(self: Pin<&mut Self>, _: &mut Context) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

impl AsyncUdpSocket for Tunnel {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        Box::pin(Writable)
    }

    fn try_send(&self, transmit: &Transmit) -> io::Result<()> {
        // A packet the tunnel can't carry is lost, as on any link.
        let _ = self.conn.send_datagram(Bytes::from(wrap(transmit.destination, transmit.contents)));
        Ok(())
    }

    fn poll_recv(
        &self,
        cx: &mut Context,
        bufs: &mut [io::IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        match self.inbox.lock().unwrap().poll_recv(cx) {
            Poll::Ready(Some((from, packet))) => {
                let n = packet.len().min(bufs[0].len());
                bufs[0][..n].copy_from_slice(&packet[..n]);
                meta[0] = RecvMeta { addr: from, len: n, stride: n, ecn: None, dst_ip: None };
                Poll::Ready(Ok(1))
            }
            // The tunnel is gone; keep() moves the endpoint back soon.
            Poll::Ready(None) | Poll::Pending => Poll::Pending,
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.public)
    }

    fn may_fragment(&self) -> bool {
        false
    }
}

fn transport() -> quinn::TransportConfig {
    let mut transport = quinn::TransportConfig::default();
    transport.initial_mtu(1400);
    transport.keep_alive_interval(Some(Duration::from_secs(15)));
    transport.datagram_receive_buffer_size(Some(4 << 20));
    transport.datagram_send_buffer_size(4 << 20);
    transport
}

/// The tunnel, up: its connection, the endpoint it runs on, and the socket over it.
type Up = (quinn::Connection, quinn::Endpoint, Arc<Tunnel>);

async fn open(gate: &Arc<Gate>, setting: &Setting) -> anyhow::Result<Up> {
    let name = setting.addr.rsplit_once(':').map_or(setting.addr.as_str(), |(n, _)| n);
    let at = tokio::net::lookup_host(&setting.addr).await?.next().context("no address for the relay")?;
    let endpoint = quinn::Endpoint::client((Ipv6Addr::UNSPECIFIED, 0).into())
        .or_else(|_| quinn::Endpoint::client(([0, 0, 0, 0], 0).into()))?;
    let crypto =
        quinn::crypto::rustls::QuicClientConfig::try_from(tls::web_client(&gate.config.extra_roots, RELAY_ALPN))?;
    let mut config = quinn::ClientConfig::new(Arc::new(crypto));
    config.transport_config(Arc::new(transport()));
    let conn = endpoint.connect_with(config, at, name)?.await.context("reaching the relay")?;
    let (mut tx, mut rx) = conn.open_bi().await?;
    wire::send(&mut tx, &Message::RelayHello { key: setting.key.clone() }).await?;
    let (addr, used, quota) = match wire::receive(&mut rx).await? {
        Message::RelayReady { addr, used, quota } => (addr.parse::<SocketAddr>()?, used, quota),
        Message::Error { error } => bail!("{error}"),
        _ => bail!("the relay answered out of turn"),
    };
    *gate.relay.lock().unwrap() = State { addr: Some(addr), used, quota, error: None };
    let (inbox_tx, inbox) = mpsc::channel(1024);
    let tunnel = Arc::new(Tunnel { conn: conn.clone(), inbox: Mutex::new(inbox), public: addr });
    let reader = conn.clone();
    tokio::spawn(async move {
        while let Ok(datagram) = reader.read_datagram().await {
            if let Some((from, packet)) = unwrap(&datagram) {
                let _ = inbox_tx.try_send((from, Bytes::copy_from_slice(packet)));
            }
        }
    });
    let gate_for_usage = gate.clone();
    tokio::spawn(async move {
        while let Ok(Message::RelayReady { used, quota, .. }) = wire::receive(&mut rx).await {
            let mut state = gate_for_usage.relay.lock().unwrap();
            (state.used, state.quota) = (used, quota);
        }
    });
    Ok((conn, endpoint, tunnel))
}

/// The endpoint back on its own UDP port.
fn leave(gate: &Gate) {
    let port = gate.config.port;
    let socket = std::net::UdpSocket::bind((Ipv6Addr::UNSPECIFIED, port))
        .or_else(|_| std::net::UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, port)));
    match socket.and_then(|s| gate.endpoint.rebind(s)) {
        Ok(()) => eprintln!("flaq-gate: serving apps on UDP {port} again"),
        Err(err) => eprintln!("flaq-gate: couldn't take UDP {port} back: {err}"),
    }
}

/// Changed ways in: what was found or checked before no longer holds, and
/// the Connects are reached again over the new way.
fn moved(gate: &Gate) {
    routes::forget(gate);
    gate.verified.lock().unwrap().clear();
    gate.restart.send_modify(|n| *n += 1);
}

/// Keeps the tunnel up while the listing names a relay.
pub async fn keep(gate: Arc<Gate>) {
    let mut changes = gate.listing.subscribe();
    let mut up: Option<(Setting, Up)> = None;
    loop {
        let want = gate.current().filter(|l| l.on).and_then(|l| l.relay);
        let holds =
            matches!((&want, &up), (Some(w), Some((have, (conn, _, _)))) if w == have && conn.close_reason().is_none());
        if !holds {
            if up.take().is_some() {
                leave(&gate);
                *gate.relay.lock().unwrap() = State::default();
                moved(&gate);
            }
            if let Some(setting) = want {
                match open(&gate, &setting).await {
                    Ok(opened) => match gate.endpoint.rebind_abstract(opened.2.clone()) {
                        Ok(()) => {
                            eprintln!("flaq-gate: serving apps through the relay");
                            up = Some((setting, opened));
                            moved(&gate);
                        }
                        Err(err) => gate.relay.lock().unwrap().error = Some(err.to_string()),
                    },
                    Err(err) => {
                        *gate.relay.lock().unwrap() = State { error: Some(format!("{err:#}")), ..State::default() };
                    }
                }
            }
        }
        let closed = async {
            match &up {
                Some((_, (conn, _, _))) => {
                    conn.closed().await;
                }
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = changes.changed() => {}
            _ = closed => {}
            _ = tokio::time::sleep(Duration::from_secs(30)) => {}
        }
    }
}
