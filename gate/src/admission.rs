//! Answering admission (docs/CONNECT.md#reaching-a-server-admission): an app
//! that proves it holds the invite secret, or its device's route secret, or
//! asks a public server, gets the routes in, sealed so the Connect that
//! carried the request can't read them. Every answer, yes or no, leaves
//! after the same delay, so a wrong proof and an unknown device look alike,
//! and each Connect gets only so many refusals a minute.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use flaq_proto::admit::{Answer, By, Request, Sealed, proven, seal};
use flaq_proto::codec::b64d;
use flaq_proto::record::Access;

use crate::punch;
use crate::server::Gate;

const ANSWER_AFTER: Duration = Duration::from_millis(400);
const MOST_REFUSALS: u32 = 60;
const WINDOW: Duration = Duration::from_secs(60);

/// Refusals in the current minute, by the Connect that carried them.
static REFUSALS: LazyLock<Mutex<HashMap<String, (Instant, u32)>>> = LazyLock::new(Mutex::default);

fn too_many(via: &str) -> bool {
    let now = Instant::now();
    let mut all = REFUSALS.lock().unwrap();
    let (since, count) = all.entry(via.to_owned()).or_insert((now, 0));
    if now.duration_since(*since) > WINDOW {
        (*since, *count) = (now, 0);
    }
    *count >= MOST_REFUSALS
}

fn refused(via: &str) {
    if let Some((_, count)) = REFUSALS.lock().unwrap().get_mut(via) {
        *count += 1;
    }
}

async fn decide(gate: &Gate, request: &Request) -> Option<Sealed> {
    let listing = gate.current().filter(|l| l.on)?;
    if request.id != gate.id {
        return None;
    }
    let secret = match request.by {
        By::Invite => Some(b64d(&listing.invite_secret).ok()?),
        By::Device => Some(gate.device_secret(request.device?).await?),
        By::Public if listing.access == Access::Public => None,
        By::Public => return None,
    };
    if !proven(request, secret.as_deref()) {
        return None;
    }
    let answer = Answer { routes: gate.routes(), invite_epoch: listing.invite_epoch, ticket: Some(punch::issue()) };
    seal(&gate.key, request, &answer).ok()
}

/// The sealed answer to a request Connect `via` carried, or none.
pub async fn answer(gate: &Gate, via: &str, request: &Request) -> Option<Sealed> {
    let started = Instant::now();
    let sealed = if too_many(via) { None } else { decide(gate, request).await };
    if sealed.is_none() {
        refused(via);
    }
    tokio::time::sleep_until((started + ANSWER_AFTER).into()).await;
    sealed
}
