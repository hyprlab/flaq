"""The LiveKit server start.sh runs beside the web workers, which carries
calls' media (docs/ARCHITECTURE.md#calls): its keys, its configuration, the
tokens the apps join a call with, its signed webhooks, and the few things
the server asks of it. The media it passes on is sealed by the apps.

start.sh writes LiveKit's configuration with write_config() before starting it.
"""

import base64
import hashlib
import hmac
import json
import logging
import os
import secrets
import time
from pathlib import Path

import requests
from flask import current_app

from .config import write_once

log = logging.getLogger(__name__)

KEYS_FILE = ".livekit_keys"
TOKEN_HOURS = 6


def credentials(data_dir: Path | None = None) -> tuple[str, str]:
    """The API key and secret, made on first need and kept in the data
    volume, which LiveKit's configuration and the web workers share."""
    path = Path(data_dir or current_app.config["DATA_DIR"]) / KEYS_FILE
    if not path.exists():
        path.parent.mkdir(parents=True, exist_ok=True)
        write_once(path, f"FLAQ{secrets.token_hex(6)} {secrets.token_urlsafe(32)}".encode())
    key, secret = path.read_text().split()
    return key, secret


def _b64(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def _unb64(text: str) -> bytes:
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def _sign(head: str, body: str, secret: str) -> bytes:
    return hmac.new(secret.encode(), f"{head}.{body}".encode(), hashlib.sha256).digest()


def jwt(claims: dict, secret: str) -> str:
    head = _b64(b'{"alg":"HS256","typ":"JWT"}')
    body = _b64(json.dumps(claims, separators=(",", ":")).encode())
    return f"{head}.{body}.{_b64(_sign(head, body, secret))}"


def read_jwt(token: str, secret: str) -> dict | None:
    """The claims, if the token is signed with the secret and still good."""
    try:
        head, body, sig = token.split(".")
        if not hmac.compare_digest(_unb64(sig), _sign(head, body, secret)):
            return None
        claims = json.loads(_unb64(body))
    except (ValueError, TypeError):
        return None
    return claims if isinstance(claims, dict) and claims.get("exp", 0) >= time.time() else None


def room(conv_id: int) -> str:
    return f"conv-{conv_id}"


def join_token(conv_id: int, identity: str, sources: list[str], subscribe: bool) -> str:
    """What an app joins a call's room with: publishing only the sources its
    permissions allow (microphone, camera, screen_share, screen_share_audio),
    hearing the others unless deafened by the server."""
    key, secret = credentials()
    now = int(time.time())
    grant = {
        "room": room(conv_id),
        "roomJoin": True,
        "canPublish": bool(sources),
        "canPublishSources": sources,
        "canSubscribe": subscribe,
        "canPublishData": True,
    }
    return jwt(
        {"iss": key, "sub": identity, "nbf": now - 10, "exp": now + TOKEN_HOURS * 3600, "video": grant},
        secret,
    )


def webhook_event(authorization: str, body: bytes) -> dict | None:
    """A webhook's event, if LiveKit signed it: a token whose sha256 claim is
    the body's digest."""
    key, secret = credentials()
    claims = read_jwt(authorization.removeprefix("Bearer ").strip(), secret)
    digest = base64.b64encode(hashlib.sha256(body).digest()).decode()
    if (
        not claims
        or claims.get("iss") != key
        or not hmac.compare_digest(str(claims.get("sha256", "")), digest)
    ):
        return None
    try:
        return json.loads(body)
    except ValueError:
        return None


def room_service(method: str, payload: dict) -> dict | None:
    """One of LiveKit's RoomService calls, best effort: a person already gone
    is no error, and a call failing must not undo what was committed."""
    if not current_app.config["CALLS"]:
        return None
    resp = _post(method, payload)
    if resp is None or resp.status_code != 200:
        if resp is not None and resp.status_code != 404:
            log.warning("LiveKit %s answered %s: %s", method, resp.status_code, resp.text[:200])
        return None
    return resp.json()


def participants(conv_id: int) -> set[str] | None:
    """Who LiveKit has in the conversation's room: their identities, none for
    a room it doesn't have, or None when LiveKit can't be asked."""
    resp = _post("ListParticipants", {"room": room(conv_id)})
    if resp is None or resp.status_code not in (200, 404):
        return None
    found = resp.json().get("participants", []) if resp.status_code == 200 else []
    return {str(p.get("identity", "")) for p in found}


def _post(method: str, payload: dict):
    key, secret = credentials()
    now = int(time.time())
    grant = {"roomAdmin": True, "roomList": True, "room": payload.get("room", "")}
    token = jwt({"iss": key, "nbf": now - 10, "exp": now + 60, "video": grant}, secret)
    url = f"{current_app.config['LIVEKIT_URL']}/twirp/livekit.RoomService/{method}"
    try:
        return requests.post(url, json=payload, headers={"Authorization": f"Bearer {token}"}, timeout=5)
    except requests.RequestException as exc:
        log.warning("LiveKit %s failed: %s", method, exc)
        return None


def remove(conv_id: int, identity: str) -> None:
    room_service("RemoveParticipant", {"room": room(conv_id), "identity": identity})


def set_permission(conv_id: int, identity: str, sources: list[str], subscribe: bool) -> None:
    permission = {
        "canPublish": bool(sources),
        "canPublishSources": sources,
        "canSubscribe": subscribe,
        "canPublishData": True,
    }
    room_service("UpdateParticipant", {"room": room(conv_id), "identity": identity, "permission": permission})


def config_yaml(data_dir: Path, public_ip: str | None = None) -> str:
    """LiveKit's configuration: signaling on 7880 for the web workers to relay
    (rtc_proxy.py), media on one UDP port and one TCP port, at `public_ip`
    (by default CALL_PUBLIC_IP), or where LiveKit's own STUN lookup finds."""
    key, secret = credentials(data_dir)
    if public_ip is None:
        public_ip = os.environ.get("CALL_PUBLIC_IP", "").strip()
    rtc = [
        f"  tcp_port: {int(os.environ.get('CALL_TCP_PORT', 7881))}",
        f"  udp_port: {int(os.environ.get('CALL_UDP_PORT', 7882))}",
        f"  use_external_ip: {'false' if public_ip else 'true'}",
    ]
    if public_ip:
        rtc.append(f"  node_ip: {json.dumps(public_ip)}")
    lines = [
        "port: 7880",
        "logging:",
        "  level: warn",
        "rtc:",
        *rtc,
        "keys:",
        f"  {key}: {secret}",
        "webhook:",
        f"  api_key: {key}",
        "  urls:",
        "    - http://127.0.0.1:8000/internal/livekit",
        "room:",
        "  empty_timeout: 30",
        "  departure_timeout: 10",
    ]
    return "\n".join(lines) + "\n"


def write_config(target: str, public_ip: str | None = None) -> None:
    path = Path(target)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as f:
        f.write(config_yaml(Path(os.environ.get("DATA_DIR", path.parent)), public_ip))
