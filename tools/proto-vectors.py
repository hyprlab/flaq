#!/usr/bin/env python3
"""Cross-check Flaq Connect's protocol in crates/flaq-proto against the reference.

    tools/proto-vectors.py write FILE   made by tools/flaqproto.py, for
                                        flaq-proto's tests to check
    tools/proto-vectors.py check FILE   check what flaq-proto made
                                        (cargo run --example proto-vectors)

Both files hold the same shape: a server key and its record, an admission
request with the private key that opens its sealed answer, and a control
proof, with the secrets that made them.
"""

import json
import sys
from datetime import UTC, datetime, timedelta
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import flaqcrypto as fc  # noqa: E402
import flaqproto as fp  # noqa: E402
from cryptography.hazmat.primitives.asymmetric import ec  # noqa: E402

NOW = datetime(2026, 12, 1, 10, 0, tzinfo=UTC)
INVITE = bytes(range(32))
HOST = "connect.example"
NONCE = fc.b64e(bytes(range(16, 32)))
ANSWER = {
    "routes": [{"kind": "quic", "addr": "203.0.113.5:4433"}, {"kind": "punch", "via": HOST}],
    "invite_epoch": 3,
}
CONNECTS = ["connect.example", "connect.other.org"]


def write(path: str) -> None:
    server = ec.generate_private_key(ec.SECP256R1())
    record = fp.make_record(
        server, 42, "Ana's server", "invite", None, CONNECTS, now=NOW, life=timedelta(hours=24)
    )
    request, eph = fp.ask(fp.id_for(fc.b64d(fc.spki(server.public_key()))), "invite", INVITE)
    vectors = {
        "server_key": fp.pkcs8(server),
        "record": record,
        "request": request,
        "eph": fp.pkcs8(eph),
        "answer": fp.seal_answer(server, request, ANSWER),
        "control_sig": fp.control_proof(server, HOST, NONCE),
    }
    Path(path).write_text(json.dumps(vectors, indent=1) + "\n")


def check(path: str) -> None:
    """Checks what flaq-proto made, with the private keys it exported."""
    v = json.loads(Path(path).read_text())
    server = fp.load_pkcs8(v["server_key"])
    public = fc.spki(server.public_key())
    server_id = fp.id_for(fc.b64d(public))
    body = fp.open_record(v["record"], server_id, 42, now=NOW + timedelta(minutes=1))
    assert (body["name"], body["connect"], body["access"]) == ("Ana's server", CONNECTS, "invite"), (
        "record differs"
    )
    assert fp.proven(v["request"], INVITE), "admission proof differs"
    assert not fp.proven(v["request"], bytes(32)), "a wrong secret passes"
    opened = fp.open_answer(fp.load_pkcs8(v["eph"]), public, v["request"], v["answer"])
    assert opened == ANSWER, "admission answer differs"
    fp.control_check(public, HOST, NONCE, v["control_sig"])
    print(f"{path}: the reference accepts everything")


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ("write", "check"):
        sys.exit(__doc__)
    {"write": write, "check": check}[sys.argv[1]](sys.argv[2])
