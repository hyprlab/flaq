//! The gates connected now, by server id: how to send each one a message,
//! the address it is seen from, and the questions waiting for its answer.
//! Held in memory only; a gate's address is never kept beyond its
//! connection, and given out only to an app the gate admitted.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flaq_proto::admit::{Request, Sealed};
use flaq_proto::control::Message;
use tokio::sync::{mpsc, oneshot};

/// How long an app waits for a gate's answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);

/// A gate's answer to a question Connect passed on.
pub enum Reply {
    Admitted(Option<Sealed>),
    Punched(bool),
}

pub struct Link {
    /// Which connection this is, so a closing one doesn't remove its successor.
    pub serial: u64,
    pub key: String,
    /// Where the gate is seen from: what an app punching through is told.
    pub addr: SocketAddr,
    pub out: mpsc::Sender<Message>,
    /// The connection itself, for the operator to end.
    conn: quinn::Connection,
    pending: Mutex<HashMap<u64, oneshot::Sender<Reply>>>,
}

#[derive(Default)]
pub struct Gates {
    links: Mutex<HashMap<String, Arc<Link>>>,
    next: AtomicU64,
}

/// What became of an admission request.
pub enum Admitted {
    Answer(Sealed),
    Refused,
    Offline,
}

impl Gates {
    pub fn add(&self, id: &str, key: String, conn: &quinn::Connection, out: mpsc::Sender<Message>) -> Arc<Link> {
        let serial = self.next.fetch_add(1, Ordering::Relaxed);
        let from = conn.remote_address();
        let addr = SocketAddr::new(from.ip().to_canonical(), from.port());
        let link = Arc::new(Link { serial, key, addr, out, conn: conn.clone(), pending: Mutex::default() });
        self.links.lock().unwrap().insert(id.to_owned(), link.clone());
        link
    }

    pub fn remove(&self, id: &str, serial: u64) {
        let mut links = self.links.lock().unwrap();
        if links.get(id).is_some_and(|l| l.serial == serial) {
            links.remove(id);
        }
    }

    pub fn link(&self, id: &str) -> Option<Arc<Link>> {
        self.links.lock().unwrap().get(id).cloned()
    }

    /// The servers whose gates are connected now: their ids, never where from.
    pub fn online(&self) -> HashSet<String> {
        self.links.lock().unwrap().keys().cloned().collect()
    }

    /// Ends server `id`'s control connection, once the operator blocked it.
    pub fn close(&self, id: &str) {
        if let Some(link) = self.link(id) {
            link.conn.close(0u32.into(), b"blocked");
        }
    }

    /// Asks the gate for server `id` something, and waits for its reply.
    async fn ask(&self, id: &str, make: impl FnOnce(u64) -> Message) -> Option<Reply> {
        let link = self.link(id)?;
        let reference = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        link.pending.lock().unwrap().insert(reference, tx);
        if link.out.send(make(reference)).await.is_err() {
            return None;
        }
        let reply = tokio::time::timeout(ANSWER_WITHIN, rx).await;
        link.pending.lock().unwrap().remove(&reference);
        reply.ok()?.ok()
    }

    /// Hands `request` to the server's gate and waits for its sealed answer.
    pub async fn admit(&self, request: Request) -> Admitted {
        let id = request.id.clone();
        match self.ask(&id, |reference| Message::Admit { reference, request }).await {
            Some(Reply::Admitted(Some(sealed))) => Admitted::Answer(sealed),
            Some(Reply::Admitted(None)) => Admitted::Refused,
            _ => Admitted::Offline,
        }
    }

    /// The gate's address for an app at `addr` holding `ticket`, once the
    /// gate has said the ticket is its own and started sending to the app.
    pub async fn punch(&self, id: &str, addr: SocketAddr, ticket: String) -> Option<SocketAddr> {
        let make = |reference| Message::Punch { reference, addr: addr.to_string(), ticket };
        match self.ask(id, make).await {
            Some(Reply::Punched(true)) => self.link(id).map(|l| l.addr),
            _ => None,
        }
    }
}

impl Link {
    /// The gate answered question `reference`.
    pub fn answered(&self, reference: u64, reply: Reply) {
        if let Some(waiting) = self.pending.lock().unwrap().remove(&reference) {
            let _ = waiting.send(reply);
        }
    }
}
