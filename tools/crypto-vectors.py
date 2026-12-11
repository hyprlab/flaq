#!/usr/bin/env python3
"""Cross-check the desktop app's encryption against the reference.

    tools/crypto-vectors.py write FILE   sealed by tools/flaqcrypto.py, for
                                         flaq-core's tests to open
    tools/crypto-vectors.py check FILE   open what flaq-core sealed
                                         (cargo run --example seal-vectors)

Both files hold the same shape: the inputs, what was sealed with them, and
the values every implementation must derive exactly (the sign-in secret,
search hashes, the security code), a list of servers sealed with the
key the password gives for it, a note Bob keeps about Alice, and a
webhook's message sealed as the server seals one, with Bob's key to it.
Bob's identity has an ML-KEM key, signed, so the envelopes, the call key
and the webhook's key are hybrid; `classic_envelope` is one made for an
identity without it, as before ML-KEM.
"""

import base64
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import flaqcall  # noqa: E402
import flaqcrypto as fc  # noqa: E402
import flaqproto as fp  # noqa: E402

PASSWORD = "correct horse battery staple"
SALT = bytes(range(16))
ITERATIONS = 1000
TEXT = "Café <@7> déjà-vu, naïve RÉSUMÉ 2026 ok a"
QUERY = "cafe resu"
CONV, EPOCH = 3, 2
ALICE, BOB = 1, 2
FILE_SIZES = (0, 10, 65536, 70000)
SERVERS = b'[{"id":"q3k7m2","address":"https://chat.example"}]'
NOTE = "Met at the café; prefers mornings"
HOOK_MSG = 9
CALL = (5, 2)  # a call id and a key generation
SAID = {"webhook": {"id": 4, "name": "CI"}, "content": TEXT, "embeds": []}


def _file_data(size: int) -> bytes:
    return bytes(i % 251 for i in range(size))


def _webhook(sealed: dict, wrapped: dict) -> dict:
    return {"sealed": sealed, "key": wrapped[BOB]}


def write(path: str) -> None:
    auth, backupk = fc.derive(PASSWORD, SALT, ITERATIONS)
    alice, bob = fc.Identity.generate(), fc.Identity.generate()
    secret = fc.new_secret()
    msgkey, searchkey = fc.keys_for(secret, CONV, EPOCH)
    filekey = fc.new_secret()
    call_secret = fc.new_secret()
    vectors = {
        "auth": auth,
        "alice": {"public_key": alice.public_key, "signing_key": alice.signing_key},
        "bob": {
            "public_key": bob.public_key,
            "signing_key": bob.signing_key,
            "kem_key": bob.kem_key,
            "kem_sig": bob.kem_sig,
        },
        "bob_backup": bob.backup(backupk, BOB),
        "envelope": fc.wrap(secret, CONV, EPOCH, BOB, 1, bob.public_key, alice, ALICE, 1, bob.kem_key),
        "classic_envelope": fc.wrap(secret, CONV, EPOCH, BOB, 1, bob.public_key, alice, ALICE, 1),
        "secret": fc.b64e(secret),
        "cipher": fc.seal({"text": TEXT, "kind": "text", "files": []}, secret, CONV, EPOCH, ALICE, alice, 1),
        "tokens": fc.index_tokens(TEXT, searchkey),
        "query": fc.query_tokens(QUERY, searchkey),
        "file_key": fc.b64e(filekey),
        "files": {str(n): fc.b64e(fc.seal_file(_file_data(n), filekey)) for n in FILE_SIZES},
        "servers": fp.seal_servers(
            fc.list_key(PASSWORD, SALT, ITERATIONS), fc.account_id(alice.signing_key), SERVERS
        ),
        "safety": fc.safety_code(
            (fc.account_id(alice.signing_key), alice.public_key, alice.signing_key),
            (fc.account_id(bob.signing_key), bob.public_key, bob.signing_key),
        ),
        "note": fp.seal_note(bob, ALICE, NOTE),
        "webhook": _webhook(*fc.seal_webhook(SAID, CONV, HOOK_MSG, {BOB: (1, bob.public_key, bob.kem_key)})),
        "call_secret": fc.b64e(call_secret),
        "call_envelope": flaqcall.wrap(
            call_secret, CONV, *CALL, BOB, 1, bob.public_key, alice, ALICE, 1, bob.kem_key
        ),
        "media_key": fc.b64e(flaqcall.media_key(call_secret, CONV, *CALL)),
    }
    Path(path).write_text(json.dumps(vectors, indent=1) + "\n")


def check(path: str) -> None:
    """Opens what the desktop app sealed, with the private keys it exported."""
    v = json.loads(Path(path).read_text())
    auth, backupk = fc.derive(PASSWORD, SALT, ITERATIONS)
    assert v["auth"] == auth, "sign-in secret differs"
    bob = fc.Identity.from_backup(v["bob_backup"], backupk, BOB)
    assert bob.public_key == v["bob"]["public_key"], "backup holds other keys"
    assert bob.kem_key == v["bob"]["kem_key"], "backup holds another ML-KEM key"
    fc.check_kem(v["bob"]["signing_key"], v["bob"]["kem_key"], v["bob"]["kem_sig"])
    assert "kem" in v["envelope"] and "kem" not in v["classic_envelope"], "envelopes of the wrong kind"
    secret = fc.unwrap(v["envelope"], CONV, EPOCH, BOB, 1, bob, v["alice"]["signing_key"])
    classic = fc.unwrap(v["classic_envelope"], CONV, EPOCH, BOB, 1, bob, v["alice"]["signing_key"])
    assert classic == secret, "the two envelopes hold other secrets"
    payload = fc.open_message(v["cipher"], secret, CONV, ALICE, v["alice"]["signing_key"])
    assert payload["text"] == TEXT, "message text differs"
    _, searchkey = fc.keys_for(secret, CONV, EPOCH)
    assert v["tokens"] == fc.index_tokens(TEXT, searchkey), "search hashes differ"
    assert v["query"] == fc.query_tokens(QUERY, searchkey), "query hashes differ"
    filekey = base64.urlsafe_b64decode(v["file_key"] + "==")
    for size, blob in v["files"].items():
        assert fc.open_file(fc.b64d(blob), filekey) == _file_data(int(size)), f"file of {size} differs"
    people = [
        (fc.account_id(v[w]["signing_key"]), v[w]["public_key"], v[w]["signing_key"])
        for w in ("alice", "bob")
    ]
    expected = fc.safety_code(*people)
    assert v["safety"] == expected, "security code differs"
    listk, alice = fc.list_key(PASSWORD, SALT, ITERATIONS), fc.account_id(v["alice"]["signing_key"])
    assert fp.open_servers(listk, alice, v["servers"]) == SERVERS, "server list differs"
    assert fp.open_note(bob, ALICE, v["note"]) == NOTE, "note differs"
    hook = v["webhook"]
    assert "kem" in hook["key"], "the webhook's key isn't hybrid"
    assert fc.open_webhook(hook["sealed"], hook["key"], CONV, HOOK_MSG, BOB, bob.ecdh, bob.kem) == SAID, (
        "webhook differs"
    )
    assert "kem" in v["call_envelope"], "the call key isn't hybrid"
    call_secret = flaqcall.unwrap(v["call_envelope"], CONV, *CALL, BOB, 1, bob, v["alice"]["signing_key"])
    assert fc.b64e(flaqcall.media_key(call_secret, CONV, *CALL)) == v["media_key"], "call key differs"
    print(f"{path}: the reference opens everything")


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ("write", "check"):
        sys.exit(__doc__)
    {"write": write, "check": check}[sys.argv[1]](sys.argv[2])
