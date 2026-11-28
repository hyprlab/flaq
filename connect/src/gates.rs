//! The gates connected now, by server id: how to send each one a message,
//! and the admission requests waiting for its answer. Held in memory only;
//! a gate's address is never kept beyond its connection.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use flaq_proto::admit::{Request, Sealed};
use flaq_proto::control::Message;
use tokio::sync::{mpsc, oneshot};

/// How long an app waits for a gate's answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);

pub struct Link {
    /// Which connection this is, so a closing one doesn't remove its successor.
    pub serial: u64,
    pub key: String,
    pub out: mpsc::Sender<Message>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Option<Sealed>>>>,
}

#[derive(Default)]
pub struct Gates {
    links: Mutex<HashMap<String, std::sync::Arc<Link>>>,
    next: AtomicU64,
}

/// What became of an admission request.
pub enum Admitted {
    Answer(Sealed),
    Refused,
    Offline,
}

impl Gates {
    pub fn add(&self, id: &str, key: String, out: mpsc::Sender<Message>) -> std::sync::Arc<Link> {
        let serial = self.next.fetch_add(1, Ordering::Relaxed);
        let link = std::sync::Arc::new(Link { serial, key, out, pending: Mutex::default() });
        self.links.lock().unwrap().insert(id.to_owned(), link.clone());
        link
    }

    pub fn remove(&self, id: &str, serial: u64) {
        let mut links = self.links.lock().unwrap();
        if links.get(id).is_some_and(|l| l.serial == serial) {
            links.remove(id);
        }
    }

    pub fn online(&self, id: &str) -> bool {
        self.links.lock().unwrap().contains_key(id)
    }

    /// Hands `request` to the server's gate and waits for its sealed answer.
    pub async fn admit(&self, request: Request) -> Admitted {
        let Some(link) = self.links.lock().unwrap().get(&request.id).cloned() else { return Admitted::Offline };
        let reference = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        link.pending.lock().unwrap().insert(reference, tx);
        if link.out.send(Message::Admit { reference, request }).await.is_err() {
            return Admitted::Offline;
        }
        let answer = tokio::time::timeout(ANSWER_WITHIN, rx).await;
        link.pending.lock().unwrap().remove(&reference);
        match answer {
            Ok(Ok(Some(sealed))) => Admitted::Answer(sealed),
            Ok(Ok(None)) => Admitted::Refused,
            _ => Admitted::Offline,
        }
    }
}

impl Link {
    /// The gate answered request `reference`.
    pub fn answered(&self, reference: u64, answer: Option<Sealed>) {
        if let Some(waiting) = self.pending.lock().unwrap().remove(&reference) {
            let _ = waiting.send(answer);
        }
    }
}
