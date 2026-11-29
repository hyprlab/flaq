//! What tools/flaqproto.py made (tests/vectors.json, written by
//! `tools/proto-vectors.py write`) checks out here too.

use chrono::{DateTime, Duration};
use flaq_proto::account::{self, Handle, Passport, account_id, join_check, move_check, open_servers};
use flaq_proto::admit::{Answer, Pending, Request, Route, Sealed, proven};
use flaq_proto::codec::{load_private, spki};
use flaq_proto::control::check;
use flaq_proto::id::id_of;
use flaq_proto::record::{Access, Expect, Record, open};
use serde::Deserialize;

#[derive(Deserialize)]
struct Vectors {
    server_key: String,
    record: Record,
    request: Request,
    eph: String,
    answer: Sealed,
    control_sig: String,
    account_sign_key: String,
    passport: Passport,
    join_sig: String,
    move_sig: String,
    servers: String,
}

#[test]
fn the_reference_vectors_check_out() {
    let v: Vectors = serde_json::from_str(include_str!("vectors.json")).unwrap();
    let server = load_private(&v.server_key).unwrap();
    let (id, key) = (id_of(&server.public_key()), spki(&server.public_key()));
    let now = DateTime::parse_from_rfc3339("2026-12-01T10:01:00Z").unwrap().to_utc();
    let body = open(&v.record, &Expect { id: Some(&id), seq: 42 }, now).unwrap();
    assert_eq!((body.name.as_str(), body.access, body.connect.len()), ("Ana's server", Access::Invite, 2));
    assert!(open(&v.record, &Expect::default(), now + Duration::hours(25)).is_err());

    let invite: Vec<u8> = (0..32).collect();
    assert!(proven(&v.request, Some(&invite)));
    assert!(!proven(&v.request, Some(&[0; 32])));
    let pending = Pending::resume(load_private(&v.eph).unwrap(), v.request);
    let answer = pending.open(&key, &v.answer).unwrap();
    let want = Answer {
        routes: vec![Route::Quic { addr: "203.0.113.5:4433".into() }, Route::Punch { via: "connect.example".into() }],
        invite_epoch: 3,
        ticket: None,
    };
    assert_eq!(answer, want);

    let nonce = flaq_proto::codec::b64e(&(16..32).collect::<Vec<u8>>());
    assert!(check(&key, "connect.example", &nonce, &v.control_sig).is_ok());

    let sign = spki(&load_private(&v.account_sign_key).unwrap().public_key());
    let acct = account_id(&sign).unwrap();
    let (body, handle) = account::open(&v.passport, &key, now).unwrap();
    assert_eq!(
        (handle.to_string(), &body.account, &body.keys.sign, body.keys_version),
        ("@ana@home.example".into(), &acct, &sign, 3)
    );
    assert!(join_check(&sign, &id, &nonce, &v.join_sig).is_ok());
    assert!(move_check(&sign, &acct, &Handle::parse("@ana@new.example").unwrap(), &v.move_sig).is_ok());
    let listk: [u8; 32] = (64..96).collect::<Vec<u8>>().try_into().unwrap();
    let list = open_servers(&listk, &acct, &v.servers).unwrap();
    assert_eq!(list, br#"[{"id":"q3k7m2","address":"https://chat.example"}]"#);
}
