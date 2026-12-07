"""LiveKit kept at the right public address: the STUN lookup, and the restart
when a home's address moves (livekit_supervisor.py)."""

import socket
import struct
import subprocess
import threading

from flaq import livekit_api
from flaq import livekit_supervisor as sup


def answer(transaction: bytes, ip: str, port: int = 40000, xor: bool = True) -> bytes:
    """A STUN binding success saying the request came from `ip`."""
    raw = int.from_bytes(socket.inet_aton(ip), "big")
    kind = sup.XOR_MAPPED_ADDRESS if xor else sup.MAPPED_ADDRESS
    if xor:
        raw ^= sup.MAGIC
        port ^= sup.MAGIC >> 16
    unknown = struct.pack("!HH", 0x8022, 5) + b"flaq\0" + b"\0\0\0"  # SOFTWARE, padded
    value = struct.pack("!BBHI", 0, 1, port, raw)
    body = unknown + struct.pack("!HH", kind, len(value)) + value
    return struct.pack("!HHI", sup.BINDING_SUCCESS, len(body), sup.MAGIC) + transaction + body


def test_stun_answers_are_read():
    t = b"0123456789ab"
    assert sup.mapped_address(answer(t, "203.0.113.7"), t) == "203.0.113.7"
    assert sup.mapped_address(answer(t, "198.51.100.2", xor=False), t) == "198.51.100.2"
    assert sup.mapped_address(answer(t, "203.0.113.7"), b"another one!") is None
    assert sup.mapped_address(b"short", t) is None


def fake_stun_server(ip: str) -> tuple[str, threading.Thread]:
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(("127.0.0.1", 0))

    def serve():
        with s:
            request, sender = s.recvfrom(2048)
            s.sendto(answer(request[8:20], ip), sender)

    thread = threading.Thread(target=serve, daemon=True)
    thread.start()
    return f"127.0.0.1:{s.getsockname()[1]}", thread


def test_the_first_stun_server_that_answers_gives_the_address():
    quiet = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    quiet.bind(("127.0.0.1", 0))
    closed = quiet.getsockname()[1]
    quiet.close()  # nothing listens there now
    server, thread = fake_stun_server("203.0.113.9")
    assert sup.public_address((f"127.0.0.1:{closed}", "not a server", server)) == "203.0.113.9"
    thread.join(1)


class FakeLiveKit:
    """A LiveKit that runs until stopped, or stops by itself after `life` waits."""

    def __init__(self, life: int = 99):
        self.life, self.stopped = life, False

    def wait(self, timeout=None):
        self.life -= 1
        if self.stopped or self.life <= 0:
            return 0
        raise subprocess.TimeoutExpired("livekit-server", timeout)

    def terminate(self):
        self.stopped = True

    def kill(self):
        self.stopped = True


def test_livekit_restarts_when_the_address_moves():
    seen = iter(["203.0.113.1", None, "203.0.113.1", "203.0.113.2"])
    server = FakeLiveKit()
    sup.watch(server, "203.0.113.1", look=lambda: next(seen))
    # The same address and a failed lookup leave it be; a new one stops it.
    assert server.stopped and next(seen, "all asked") == "all asked"


def test_livekit_stopping_by_itself_ends_the_watch():
    server = FakeLiveKit(life=2)
    sup.watch(server, "203.0.113.1", look=lambda: "203.0.113.1")
    assert not server.stopped


def test_the_address_found_is_given_to_livekit(tmp_path, monkeypatch):
    monkeypatch.setenv("CALL_PUBLIC_IP", "198.51.100.9")
    found = livekit_api.config_yaml(tmp_path, "203.0.113.4")
    assert 'node_ip: "203.0.113.4"' in found and "use_external_ip: false" in found
    assert "use_external_ip: true" in livekit_api.config_yaml(tmp_path, "")
