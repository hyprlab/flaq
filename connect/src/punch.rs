//! An app punching through to a server (docs/CONNECT.md#punching-through):
//! it connects here from the socket it will reach the server from, so its
//! outside address is the one seen here, and shows the ticket from its
//! admission answer. Only when the server's gate says the ticket is its own
//! does the app learn the gate's address; the gate meanwhile sends toward
//! the app's.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use flaq_proto::control::Message;

use crate::Connect;
use crate::quic::{receive, send};

/// Punches one address may ask for a minute.
const MOST: u32 = 20;

static ASKS: LazyLock<Mutex<HashMap<IpAddr, (Instant, u32)>>> = LazyLock::new(Mutex::default);

fn too_many(ip: IpAddr) -> bool {
    let now = Instant::now();
    let mut asks = ASKS.lock().unwrap();
    asks.retain(|_, (since, _)| now.duration_since(*since) < Duration::from_secs(60));
    let (_, count) = asks.entry(ip).or_insert((now, 0));
    *count += 1;
    *count > MOST
}

pub async fn app(connect: Arc<Connect>, conn: quinn::Connection) {
    let from = conn.remote_address();
    let from = SocketAddr::new(from.ip().to_canonical(), from.port());
    let Ok(Ok((mut tx, mut rx))) = tokio::time::timeout(Duration::from_secs(10), conn.accept_bi()).await else {
        return;
    };
    let Ok(Message::PunchAsk { id, ticket }) = receive(&mut rx).await else { return };
    let reply = if too_many(from.ip()) {
        Message::Error { error: "Too many attempts. Wait a minute and try again.".into() }
    } else {
        match connect.gates.punch(&id, from, ticket).await {
            Some(addr) => {
                crate::stats::count(&connect.store, crate::stats::PUNCHED);
                Message::PunchGo { addr: addr.to_string() }
            }
            None => {
                crate::stats::count(&connect.store, crate::stats::PUNCH_FAILED);
                Message::Error { error: "The server didn't agree to it, or is offline.".into() }
            }
        }
    };
    let _ = send(&mut tx, &reply).await;
    let _ = tx.finish();
    // Until the app has read the answer and closes.
    let _ = tokio::time::timeout(Duration::from_secs(5), conn.closed()).await;
}
