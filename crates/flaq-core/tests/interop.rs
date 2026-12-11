//! Opens what the reference implementation sealed: tests/vectors.json,
//! written by `tools/crypto-vectors.py write`. Its inputs are constants
//! shared with that script and with examples/seal-vectors.rs.

use flaq_core::codec::{b64d, key32};
use flaq_core::envelope::{Envelope, unwrap};
use flaq_core::file::open_file;
use flaq_core::identity::{Identity, derive, derive_all};
use flaq_core::kem;
use flaq_core::message::{Cipher, keys_for, open};
use flaq_core::safety::{Person, safety_code};
use flaq_core::search::{index_tokens, query_token, query_words};
use flaq_proto::account::{account_id, open_servers};
use serde_json::Value;

const PASSWORD: &str = "correct horse battery staple";
const ITERATIONS: u32 = 1000;
const TEXT: &str = "Café <@7> déjà-vu, naïve RÉSUMÉ 2026 ok a";
const QUERY: &str = "cafe resu";
const CONV: i64 = 3;
const EPOCH: i64 = 2;
const ALICE: i64 = 1;
const BOB: i64 = 2;
const NOTE: &str = "Met at the café; prefers mornings";

fn vectors() -> Value {
    serde_json::from_str(include_str!("vectors.json")).expect("vectors.json is JSON")
}

fn salt() -> Vec<u8> {
    (0u8..16).collect()
}

fn file_data(size: usize) -> Vec<u8> {
    (0..size).map(|i| (i % 251) as u8).collect()
}

fn s<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    path.iter().fold(v, |v, k| &v[*k]).as_str().expect("a string")
}

#[test]
fn opens_everything_the_reference_sealed() {
    let v = vectors();
    let (auth, backupk) = derive(PASSWORD, &salt(), ITERATIONS);
    assert_eq!(auth, s(&v, &["auth"]));

    let bob = Identity::from_backup(s(&v, &["bob_backup"]), &backupk, BOB).expect("backup opens");
    assert_eq!(bob.public_key(), s(&v, &["bob", "public_key"]));
    assert_eq!(bob.signing_key(), s(&v, &["bob", "signing_key"]));

    assert_eq!(bob.kem_key().as_deref(), Some(s(&v, &["bob", "kem_key"])), "the backup holds the ML-KEM key");
    let bob_signing = s(&v, &["bob", "signing_key"]);
    kem::check(bob_signing, s(&v, &["bob", "kem_key"]), s(&v, &["bob", "kem_sig"])).expect("Bob signed his ML-KEM key");

    let env: Envelope = serde_json::from_value(v["envelope"].clone()).unwrap();
    assert!(env.kem.is_some(), "the envelope is hybrid");
    let alice_signing = s(&v, &["alice", "signing_key"]);
    let secret = unwrap(&env, CONV, EPOCH, BOB, 1, &bob, alice_signing).expect("envelope opens");
    assert_eq!(secret, key32(&b64d(s(&v, &["secret"])).unwrap()).unwrap());
    let classic: Envelope = serde_json::from_value(v["classic_envelope"].clone()).unwrap();
    assert!(classic.kem.is_none());
    assert_eq!(unwrap(&classic, CONV, EPOCH, BOB, 1, &bob, alice_signing).expect("a classic envelope opens"), secret);

    let keys = keys_for(&secret, CONV, EPOCH);
    let cipher: Cipher = serde_json::from_value(v["cipher"].clone()).unwrap();
    let payload = open(&cipher, &keys, CONV, ALICE, alice_signing).expect("message opens");
    assert_eq!(payload["text"], TEXT);

    let tokens: Vec<String> = serde_json::from_value(v["tokens"].clone()).unwrap();
    assert_eq!(index_tokens(TEXT, &keys.search), tokens);
    let query: Vec<String> = query_words(QUERY).iter().map(|w| query_token(w, &keys.search)).collect();
    assert_eq!(query, serde_json::from_value::<Vec<String>>(v["query"].clone()).unwrap());

    let file_key = key32(&b64d(s(&v, &["file_key"])).unwrap()).unwrap();
    for (size, blob) in v["files"].as_object().unwrap() {
        let plain = open_file(&b64d(blob.as_str().unwrap()).unwrap(), &file_key).expect("file opens");
        assert_eq!(plain, file_data(size.parse().unwrap()), "file of {size}");
    }

    let person = |who: &str| {
        let signing = s(&v, &[who, "signing_key"]).to_owned();
        (account_id(&signing).unwrap(), s(&v, &[who, "public_key"]).to_owned(), signing)
    };
    let (a, b) = (person("alice"), person("bob"));
    let code = safety_code(
        &Person { id: &b.0, public_key: &b.1, signing_key: &b.2 },
        &Person { id: &a.0, public_key: &a.1, signing_key: &a.2 },
    )
    .unwrap();
    assert_eq!(code, serde_json::from_value::<Vec<String>>(v["safety"].clone()).unwrap());

    let listk = derive_all(PASSWORD, &salt(), ITERATIONS).listk;
    let list = open_servers(&listk, &a.0, s(&v, &["servers"])).expect("the server list opens");
    assert_eq!(list, br#"[{"id":"q3k7m2","address":"https://chat.example"}]"#);

    assert_eq!(bob.open_note(ALICE, s(&v, &["note"])).expect("the note opens"), NOTE);
    assert!(bob.open_note(BOB, s(&v, &["note"])).is_err(), "a note is about one person");

    let sealed = serde_json::from_value(v["webhook"]["sealed"].clone()).unwrap();
    let key: flaq_core::webhook::WrappedKey = serde_json::from_value(v["webhook"]["key"].clone()).unwrap();
    assert!(key.kem.is_some(), "the webhook's key is hybrid");
    let said = flaq_core::webhook::open(&sealed, &key, CONV, 9, BOB, &bob).expect("the webhook's message opens");
    assert_eq!(said, serde_json::json!({"webhook": {"id": 4, "name": "CI"}, "content": TEXT, "embeds": []}));
}

#[test]
fn opens_the_reference_call_key() {
    use flaq_core::call_key::{Generation, media_key, unwrap as unwrap_call};

    let v = vectors();
    let (_, backupk) = derive(PASSWORD, &salt(), ITERATIONS);
    let bob = Identity::from_backup(s(&v, &["bob_backup"]), &backupk, BOB).expect("backup opens");
    let env: Envelope = serde_json::from_value(v["call_envelope"].clone()).unwrap();
    let at = Generation { conv_id: CONV, call_id: 5, generation: 2 };
    let alice_signing = s(&v, &["alice", "signing_key"]);
    let secret = unwrap_call(&env, at, BOB, 1, &bob, alice_signing).expect("the call key opens");
    assert_eq!(secret, key32(&b64d(s(&v, &["call_secret"])).unwrap()).unwrap());
    assert_eq!(b64d(s(&v, &["media_key"])).unwrap(), media_key(&secret, at));
    let other = Generation { generation: 3, ..at };
    assert!(unwrap_call(&env, other, BOB, 1, &bob, alice_signing).is_err(), "a key is for one generation");
    assert!(unwrap(&env, CONV, 5, BOB, 1, &bob, alice_signing).is_err(), "a call key is no epoch's");
}

#[test]
fn refuses_a_hybrid_envelope_without_its_ml_kem_half() {
    let v = vectors();
    let (_, backupk) = derive(PASSWORD, &salt(), ITERATIONS);
    let bob = Identity::from_backup(s(&v, &["bob_backup"]), &backupk, BOB).unwrap();
    let alice_signing = s(&v, &["alice", "signing_key"]);
    let env: Envelope = serde_json::from_value(v["envelope"].clone()).unwrap();
    let stripped = Envelope { kem: None, ..env.clone() };
    assert!(unwrap(&stripped, CONV, EPOCH, BOB, 1, &bob, alice_signing).is_err(), "the signature covers it");
    let without = Identity { kem: None, ..bob };
    assert!(unwrap(&env, CONV, EPOCH, BOB, 1, &without, alice_signing).is_err(), "ECDH alone doesn't open it");
}

#[test]
fn refuses_a_tampered_message() {
    let v = vectors();
    let (_, backupk) = derive(PASSWORD, &salt(), ITERATIONS);
    let bob = Identity::from_backup(s(&v, &["bob_backup"]), &backupk, BOB).unwrap();
    let env: Envelope = serde_json::from_value(v["envelope"].clone()).unwrap();
    let alice_signing = s(&v, &["alice", "signing_key"]);
    let secret = unwrap(&env, CONV, EPOCH, BOB, 1, &bob, alice_signing).unwrap();
    let mut cipher: Cipher = serde_json::from_value(v["cipher"].clone()).unwrap();
    cipher.kv = 2;
    assert!(open(&cipher, &keys_for(&secret, CONV, EPOCH), CONV, ALICE, alice_signing).is_err());
    // Bob's own signing key is not Alice's.
    assert!(unwrap(&env, CONV, EPOCH, BOB, 1, &bob, &bob.signing_key()).is_err());
    assert!(Identity::from_backup(s(&v, &["bob_backup"]), &[0u8; 32], BOB).is_err());
}

#[test]
fn search_words_match_the_web_client() {
    assert_eq!(flaq_core::search::words(TEXT), ["cafe", "deja", "vu", "naive", "resume", "2026", "ok", "a"]);
}
