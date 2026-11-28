//! How the gate is doing, for the admin console's Connect page
//! (connect.gate_status): each Connect's state and the checked ways in,
//! rewritten to gate-status.json in the data directory every few seconds.
//! The console treats a file older than two minutes as a gate that stopped.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use crate::server::Gate;

const FILE: &str = "gate-status.json";
const EVERY: Duration = Duration::from_secs(10);

/// What a Connect said about the name claimed on it.
#[derive(Clone, Debug)]
pub struct NameState {
    pub name: String,
    pub ok: bool,
    pub error: String,
}

#[derive(Clone, Debug)]
pub enum ConnectState {
    Connecting,
    Listed,
    Failed { error: String },
}

fn snapshot(gate: &Gate) -> serde_json::Value {
    let connects: Vec<_> = gate
        .connects
        .lock()
        .unwrap()
        .iter()
        .map(|(host, state)| {
            let mut row = match state {
                ConnectState::Connecting => json!({"host": host, "state": "connecting"}),
                ConnectState::Listed => json!({"host": host, "state": "listed"}),
                ConnectState::Failed { error } => json!({"host": host, "state": "failed", "error": error}),
            };
            if let Some(n) = gate.names.lock().unwrap().get(host) {
                row["name"] = json!({"name": n.name, "ok": n.ok, "error": n.error});
            }
            row
        })
        .collect();
    let mut routes: Vec<_> = gate.verified.lock().unwrap().keys().map(|a| json!({"kind": "quic", "addr": a})).collect();
    let relay = gate.hidden().then(|| {
        let state = gate.relay.lock().unwrap().clone();
        json!({"addr": state.addr, "used": state.used, "quota": state.quota, "error": state.error})
    });
    if gate.hidden() {
        routes = gate.relayed().map(|a| json!({"kind": "relay", "addr": a})).into_iter().collect();
    }
    json!({"id": gate.id, "connects": connects, "routes": routes, "relay": relay})
}

pub async fn write(gate: Arc<Gate>) {
    let path = gate.config.data_dir.join(FILE);
    let aside = gate.config.data_dir.join(format!("{FILE}.tmp"));
    loop {
        let bytes = serde_json::to_vec(&snapshot(&gate)).expect("the status serializes");
        if tokio::fs::write(&aside, bytes).await.is_ok() {
            let _ = tokio::fs::rename(&aside, &path).await;
        }
        tokio::time::sleep(EVERY).await;
    }
}
