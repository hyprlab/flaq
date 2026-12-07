"""Keeps LiveKit running for calls, at the right public address.

LiveKit tells the apps one address to send calls' media to. A server at home
often has a public address its provider changes now and then, and LiveKit
looks it up only when it starts, so this looks it up (over STUN, as LiveKit
does), gives it to LiveKit, and every five minutes looks again: when it has
moved, LiveKit starts again at the new one. Calls in progress drop then, as
they would anyway; the apps join again. CALL_PUBLIC_IP set pins the address
and nothing is looked up. LiveKit stopping by itself is started again too.

Run by start.sh as `python -m flaq.livekit_supervisor <config path>`."""

import ipaddress
import os
import secrets
import socket
import struct
import subprocess
import sys
import time

from .livekit_api import write_config

# LiveKit's own defaults, then Cloudflare's.
STUN_SERVERS = ("stun.l.google.com:19302", "stun1.l.google.com:19302", "stun.cloudflare.com:3478")
CHECK_EVERY = 300
MAGIC = 0x2112A442
BINDING_REQUEST, BINDING_SUCCESS = 0x0001, 0x0101
MAPPED_ADDRESS, XOR_MAPPED_ADDRESS = 0x0001, 0x0020


def mapped_address(reply: bytes, transaction: bytes) -> str | None:
    """The IPv4 address a STUN binding answer says the request came from."""
    if len(reply) < 20 or reply[8:20] != transaction:
        return None
    if struct.unpack("!H", reply[:2])[0] != BINDING_SUCCESS:
        return None
    found, at = None, 20
    while at + 4 <= len(reply):
        kind, length = struct.unpack("!HH", reply[at : at + 4])
        value = reply[at + 4 : at + 4 + length]
        if kind in (MAPPED_ADDRESS, XOR_MAPPED_ADDRESS) and len(value) >= 8 and value[1] == 0x01:
            raw = int.from_bytes(value[4:8], "big")
            if kind == XOR_MAPPED_ADDRESS:
                return str(ipaddress.IPv4Address(raw ^ MAGIC))
            found = str(ipaddress.IPv4Address(raw))
        at += 4 + length + (-length % 4)
    return found


def ask(server: str, timeout: float = 3.0) -> str | None:
    """This machine's public IPv4 address, as one STUN server sees it."""
    host, _, port = server.rpartition(":")
    transaction = secrets.token_bytes(12)
    request = struct.pack("!HHI", BINDING_REQUEST, 0, MAGIC) + transaction
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.settimeout(timeout)
            s.sendto(request, (host, int(port)))
            reply, _ = s.recvfrom(2048)
    except (OSError, ValueError):
        return None
    return mapped_address(reply, transaction)


def public_address(servers=STUN_SERVERS) -> str | None:
    """The first answer from the STUN servers, or None if none answers."""
    return next((found for found in map(ask, servers) if found), None)


def stop(server: subprocess.Popen) -> None:
    server.terminate()
    try:
        server.wait(timeout=10)
    except subprocess.TimeoutExpired:
        server.kill()
        server.wait()


def watch(server: subprocess.Popen, address: str | None, look=public_address) -> None:
    """Returns when LiveKit stops, or once it has been stopped because the
    public address moved away from `address`."""
    while True:
        try:
            server.wait(timeout=CHECK_EVERY)
            return
        except subprocess.TimeoutExpired:
            pass
        now = look()
        if now and now != address:
            print(
                f"flaq: calls' public address is now {now} (was {address}); restarting LiveKit",
                file=sys.stderr,
            )
            stop(server)
            return


def run(config: str) -> None:
    fixed = os.environ.get("CALL_PUBLIC_IP", "").strip()
    while True:
        # Not found, LiveKit is left to look for itself.
        address = fixed or public_address()
        write_config(config, address or "")
        server = subprocess.Popen(["livekit-server", "--config", config])
        if fixed:
            server.wait()
        else:
            watch(server, address)
        time.sleep(2)


if __name__ == "__main__":
    run(sys.argv[1])
