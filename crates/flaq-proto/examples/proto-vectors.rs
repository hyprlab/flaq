//! Writes what flaq-proto makes, for `tools/proto-vectors.py check` to
//! accept: the same shape as tests/vectors.json.

use chrono::{DateTime, Duration};
use flaq_proto::account::{self, Handle, Keys, account_id, join_proof, move_proof, seal_servers};
use flaq_proto::admit::{Answer, Route, Secret, ask, seal};
use flaq_proto::codec::{b64e, new_key, pkcs8, spki};
use flaq_proto::control::prove;
use flaq_proto::id::id_of;
use flaq_proto::record::{Access, Draft, make};
use serde_json::json;

fn main() {
    let server = new_key();
    let now = DateTime::parse_from_rfc3339("2026-12-01T10:00:00Z").unwrap().to_utc();
    let connect = ["connect.example".to_owned(), "connect.other.org".to_owned()];
    let draft = Draft { seq: 42, name: "Ana's server", access: Access::Invite, https: None, connect: &connect };
    let record = make(&server, &draft, now, Duration::hours(24));
    let invite: Vec<u8> = (0..32).collect();
    let pending = ask(&id_of(&server.public_key()), &Secret::Invite(&invite));
    let answer = Answer {
        routes: vec![Route::Quic { addr: "203.0.113.5:4433".into() }, Route::Punch { via: "connect.example".into() }],
        invite_epoch: 3,
        ticket: None,
    };
    let nonce = b64e(&(16..32).collect::<Vec<u8>>());
    let (sign, ecdh) = (new_key(), new_key());
    let keys = Keys { ecdh: spki(&ecdh.public_key()), sign: spki(&sign.public_key()) };
    let acct = account_id(&keys.sign).unwrap();
    let handle = Handle::parse("@ana@home.example").unwrap();
    let draft = account::Draft { handle: &handle, account: &acct, keys: &keys, keys_version: 3 };
    let passport = account::issue(&server, &draft, now, Duration::hours(24));
    let listk: [u8; 32] = (64..96).collect::<Vec<u8>>().try_into().unwrap();
    let list = br#"[{"id":"q3k7m2","address":"https://chat.example"}]"#;
    let vectors = json!({
        "server_key": pkcs8(&server),
        "record": record,
        "request": pending.request(),
        "eph": pkcs8(pending.eph()),
        "answer": seal(&server, pending.request(), &answer).unwrap(),
        "control_sig": prove(&server, "connect.example", &nonce).unwrap(),
        "account_sign_key": pkcs8(&sign),
        "passport": passport,
        "join_sig": join_proof(&sign, &id_of(&server.public_key()), &nonce).unwrap(),
        "move_sig": move_proof(&sign, &acct, &Handle::parse("@ana@new.example").unwrap()),
        "servers": seal_servers(&listk, &acct, list),
    });
    println!("{}", serde_json::to_string_pretty(&vectors).unwrap());
}
