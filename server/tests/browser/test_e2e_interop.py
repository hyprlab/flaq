"""The web client's cryptography against the reference implementation:
whatever one side seals, the other opens (docs/ENCRYPTION.md). The desktop
and phone apps will be held to the same reference, so this is what keeps all
of them able to read each other."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools"))

import flaqcrypto as tc  # noqa: E402

MODULES = """
  const codec = await import("/static/js/e2e-codec.js");
  const seal = await import("/static/js/e2e-seal.js");
  const env = await import("/static/js/e2e-envelope.js");
"""


def run(page, body: str, arg=None):
    return page.evaluate(f"async (arg) => {{ {MODULES} {body} }}", arg)


def test_password_derivation_matches(page):
    salt = tc.b64e(b"0123456789abcdef")
    auth, backupk = tc.derive("correct horse", tc.b64d(salt), 1000)
    got = run(
        page,
        """
        const master = await codec.pbkdf2(arg.password, codec.b64d(arg.salt), 1000);
        return [codec.b64e(await codec.hkdf(master, "flaq/auth")), codec.b64e(await codec.hkdf(master, "flaq/backup"))];
        """,
        {"password": "correct horse", "salt": salt},
    )
    assert got == [auth, tc.b64e(backupk)]


def test_a_python_backup_opens_in_the_browser_and_signs(page):
    me = tc.Identity.generate()
    backupk = b"k" * 32
    backup = me.backup(backupk, 7)
    data = b"flaq/check"
    sig = run(
        page,
        """
        const key = await codec.aesKey(codec.b64d(arg.backupk));
        const raw = codec.b64d(arg.backup);
        const aad = codec.utf8("flaq/backup|7");
        const plain = await codec.open(key, raw.subarray(0, 12), raw.subarray(12), aad);
        const keys = JSON.parse(codec.fromUtf8(plain));
        const sign = await codec.signingPrivate(keys.sign);
        return codec.sign(sign, codec.utf8("flaq/check"));
        """,
        {"backupk": tc.b64e(backupk), "backup": backup},
    )
    tc.verify(me.signing_key, data, sig)


def test_envelopes_cross_both_ways(page):
    py = tc.Identity.generate()
    secret = tc.new_secret()
    # Two steps: the browser needs its public key before Python can wrap for it.
    browser = run(
        page,
        """
        const ecdh = await codec.newEcdh(true), sign = await codec.newSigning(true);
        window.__me = {id: 2, version: 1, ecdh: ecdh.privateKey, sign: sign.privateKey};
        return {ecdh: await codec.spki(ecdh.publicKey), sign: await codec.spki(sign.publicKey)};
        """,
    )
    envelope = tc.wrap(secret, 5, 3, 2, 1, browser["ecdh"], py, 1, 1)
    made = run(
        page,
        """
        const signer = await codec.signingPublic(arg.py_sign);
        const opened = await env.unwrap(arg.envelope, 5, 3, window.__me, signer);
        const back = await env.wrap(opened, 5, 4, {id: 1, version: 1, publicKey: arg.py_ecdh}, window.__me);
        return {secret: codec.b64e(opened), back};
        """,
        {"py_sign": py.signing_key, "py_ecdh": py.public_key, "envelope": envelope},
    )
    assert tc.b64d(made["secret"]) == secret
    assert tc.unwrap(made["back"], 5, 4, 1, 1, py, browser["sign"]) == secret


def test_messages_cross_both_ways(page):
    py = tc.Identity.generate()
    secret = tc.new_secret()
    payload = {"text": "Café at nine, <@3> 🎉", "kind": "text", "files": []}
    cipher = tc.seal(payload, secret, 4, 2, 1, py, 1)
    got = run(
        page,
        """
        const keys = await seal.deriveKeys(codec.b64d(arg.secret), 4, 2);
        const signer = await codec.signingPublic(arg.py_sign);
        const opened = await seal.openMessage(arg.cipher, keys, 4, 1, signer);
        const sign = await codec.newSigning(true);
        const me = {id: 9, version: 3, sign: sign.privateKey};
        const mine = await seal.sealMessage({text: "Reply ✓", kind: "me", files: []}, keys, 4, 2, me);
        return {opened, mine, sign: await codec.spki(sign.publicKey)};
        """,
        {"secret": tc.b64e(secret), "cipher": cipher, "py_sign": py.signing_key},
    )
    assert got["opened"] == payload
    assert tc.open_message(got["mine"], secret, 4, 9, got["sign"]) == {
        "text": "Reply ✓",
        "kind": "me",
        "files": [],
    }


def test_search_hashes_match(page):
    secret = tc.new_secret()
    text = "Deploying the CAFÉ menu: naïve résumé, <@12> x 2026 straße 東京 deploy"
    expected = tc.index_tokens(text, tc.keys_for(secret, 8, 1)[1])
    query = tc.query_tokens("cafe Deplo", tc.keys_for(secret, 8, 1)[1])
    got = run(
        page,
        """
        const keys = await seal.deriveKeys(codec.b64d(arg.secret), 8, 1);
        const words = seal.queryWords("cafe Deplo");
        return {index: await seal.indexTokens(arg.text, keys.search),
                query: await Promise.all(words.map(w => seal.queryToken(w, keys.search)))};
        """,
        {"secret": tc.b64e(secret), "text": text},
    )
    assert got["index"] == expected
    assert got["query"] == query


def test_files_cross_both_ways(page):
    data = bytes(range(256)) * 600  # spans three chunks
    filekey = tc.new_secret()
    blob = tc.seal_file(data, filekey)
    got = run(
        page,
        """
        const opened = await seal.openFile(codec.b64d(arg.blob).buffer, arg.key);
        const back = await seal.sealFile(await opened.arrayBuffer());
        return {size: opened.size, sealed: codec.b64e(new Uint8Array(await back.blob.arrayBuffer())), key: back.key};
        """,
        {"blob": tc.b64e(blob), "key": tc.b64e(filekey)},
    )
    assert got["size"] == len(data)
    assert tc.open_file(tc.b64d(got["sealed"]), tc.b64d(got["key"])) == data
