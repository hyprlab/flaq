//! Seals the shared inputs with flaq-core, for the reference to open:
//! `cargo run --example seal-vectors > out.json`, then
//! `tools/crypto-vectors.py check out.json`.

use flaq_core::codec::b64e;
use flaq_core::envelope::{Recipient, Wrapper, new_secret, wrap};
use flaq_core::file::seal_file;
use flaq_core::identity::{Identity, derive, derive_all};
use flaq_core::message::{Sender, keys_for, seal};
use flaq_core::safety::{Person, safety_code};
use flaq_core::search::{index_tokens, query_token, query_words};
use flaq_proto::account::{account_id, seal_servers};
use serde_json::json;

const TEXT: &str = "Café <@7> déjà-vu, naïve RÉSUMÉ 2026 ok a";
const CONV: i64 = 3;
const EPOCH: i64 = 2;
const ALICE: i64 = 1;
const BOB: i64 = 2;
const SERVERS: &[u8] = br#"[{"id":"q3k7m2","address":"https://chat.example"}]"#;

fn main() {
    let salt: Vec<u8> = (0u8..16).collect();
    let (auth, backupk) = derive("correct horse battery staple", &salt, 1000);
    let (alice, bob) = (Identity::generate(), Identity::generate());
    let secret = new_secret();
    let keys = keys_for(&secret, CONV, EPOCH);
    let (bob_ecdh, bob_kem) = (bob.public_key(), bob.kem_key());
    let to = Recipient { id: BOB, version: 1, public_key: &bob_ecdh, kem_key: bob_kem.as_deref() };
    let classic = Recipient { kem_key: None, ..to };
    let by = Wrapper { id: ALICE, version: 1, identity: &alice };
    let envelope = wrap(&secret, CONV, EPOCH, &to, &by).unwrap();
    let classic_envelope = wrap(&secret, CONV, EPOCH, &classic, &by).unwrap();
    let me = Sender { id: ALICE, version: 1, identity: &alice };
    let cipher = seal(&json!({"text": TEXT, "kind": "text", "files": []}), &keys, CONV, EPOCH, &me);
    let file_key = new_secret();
    let files: serde_json::Map<_, _> = [0usize, 10, 65536, 70000]
        .iter()
        .map(|&n| {
            let data: Vec<u8> = (0..n).map(|i| (i % 251) as u8).collect();
            (n.to_string(), json!(b64e(&seal_file(&data, &file_key))))
        })
        .collect();
    let (apk, ask, bpk, bsk) = (alice.public_key(), alice.signing_key(), bob.public_key(), bob.signing_key());
    let (aid, bid) = (account_id(&ask).unwrap(), account_id(&bsk).unwrap());
    let safety = safety_code(
        &Person { id: &aid, public_key: &apk, signing_key: &ask },
        &Person { id: &bid, public_key: &bpk, signing_key: &bsk },
    )
    .unwrap();
    let said = json!({"webhook": {"id": 4, "name": "CI"}, "content": TEXT, "embeds": []});
    let member = flaq_core::webhook::Member { id: BOB, version: 1, public_key: &bpk, kem_key: bob_kem.as_deref() };
    let hook = flaq_core::webhook::seal(&said, CONV, 9, &[member]).unwrap();
    let call = flaq_core::call_key::Generation { conv_id: CONV, call_id: 5, generation: 2 };
    let call_secret = new_secret();
    let call_envelope = flaq_core::call_key::wrap(&call_secret, call, &to, &by).unwrap();
    let out = json!({
        "auth": auth,
        "alice": {"public_key": apk, "signing_key": ask},
        "bob": {"public_key": bpk, "signing_key": bsk, "kem_key": bob_kem, "kem_sig": bob.kem_sig()},
        "bob_backup": bob.backup(&backupk, BOB),
        "envelope": envelope,
        "classic_envelope": classic_envelope,
        "cipher": cipher,
        "tokens": index_tokens(TEXT, &keys.search),
        "query": query_words("cafe resu").iter().map(|w| query_token(w, &keys.search)).collect::<Vec<_>>(),
        "file_key": b64e(&file_key),
        "files": files,
        "safety": safety,
        "servers": seal_servers(&derive_all("correct horse battery staple", &salt, 1000).listk, &aid, SERVERS),
        "note": bob.seal_note(ALICE, "Met at the café; prefers mornings"),
        "webhook": {"sealed": hook.0, "key": hook.1[0].1},
        "call_envelope": call_envelope,
        "media_key": b64e(&flaq_core::call_key::media_key(&call_secret, call)),
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}
