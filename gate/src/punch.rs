//! Punching through routers (docs/CONNECT.md#punching-through): every
//! admission answer carries a ticket, which the app shows a Connect along
//! with the outside address it reached the Connect from. The Connect asks
//! the gate whether the ticket is one it gave out; if so the gate starts a
//! handshake toward the app's address, which opens its own router to the
//! app, while the app's handshake to the gate opens the app's router.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use flaq_proto::codec::{b64e, random};
use flaq_proto::control::APP_ALPN;
use flaq_proto::tls;

use crate::server::Gate;

/// How long a ticket stays good, and how long the gate keeps sending.
const TICKET_LIFE: Duration = Duration::from_secs(120);
const SEND_FOR: Duration = Duration::from_secs(6);

static TICKETS: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Mutex::default);

/// A new ticket, good for a couple of minutes.
pub fn issue() -> String {
    let ticket = b64e(&random::<16>());
    let mut tickets = TICKETS.lock().unwrap();
    tickets.retain(|_, made| made.elapsed() < TICKET_LIFE);
    tickets.insert(ticket.clone(), Instant::now());
    ticket
}

pub fn valid(ticket: &str) -> bool {
    TICKETS.lock().unwrap().get(ticket).is_some_and(|made| made.elapsed() < TICKET_LIFE)
}

/// Sends toward `addr` from the gate's own socket for a few seconds: a
/// handshake no one will finish, whose packets open the gate's router to it.
pub fn open_to(gate: Arc<Gate>, addr: SocketAddr) {
    tokio::spawn(async move {
        // Pinned to no key at all: this connection is never meant to complete.
        let crypto = quinn::crypto::rustls::QuicClientConfig::try_from(tls::pinned_client(vec![0], APP_ALPN));
        let Ok(crypto) = crypto else { return };
        let config = quinn::ClientConfig::new(Arc::new(crypto));
        if let Ok(connecting) = gate.endpoint.connect_with(config, addr, "flaq") {
            let _ = tokio::time::timeout(SEND_FOR, connecting).await;
        }
    });
}
