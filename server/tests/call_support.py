"""Helpers for the call tests: voice channels made, and LiveKit's tokens
and webhooks as the real one makes and signs them (conftest.py fakes
LiveKit itself)."""

import base64
import hashlib
import json
import time

from flaq import livekit_api


def voice_channel(person, name: str = "lounge", kind: str = "voice", **extra) -> dict:
    body = {"name": name, "channel_type": kind, **extra}
    return person.ok("POST", "/api/v1/channels", body)["conversation"]


def join(person, conv_id: int, **body) -> dict:
    return person.ok("POST", f"/api/v1/calls/{conv_id}/join", body)


def claims(app, token: str) -> dict:
    with app.app_context():
        return livekit_api.read_jwt(token, livekit_api.credentials()[1])


def webhook(app, client, event: dict, secret: str | None = None):
    """A webhook signed as LiveKit signs it, or with another secret."""
    body = json.dumps(event).encode()
    with app.app_context():
        key, real = livekit_api.credentials()
    sha = base64.b64encode(hashlib.sha256(body).digest()).decode()
    token = livekit_api.jwt({"iss": key, "exp": int(time.time()) + 60, "sha256": sha}, secret or real)
    return client.post("/internal/livekit", data=body, headers={"Authorization": token})


def participant(kind: str, identity: str, room: str = "") -> dict:
    return {"event": kind, "participant": {"identity": identity}, "room": {"name": room}}


def people_in(person, conv_id: int) -> list[int]:
    calls = person.ok("GET", "/api/v1/bootstrap")["calls"]
    found = next((c for c in calls if c["conversation_id"] == conv_id), None)
    return [s["user_id"] for s in found["voice_states"]] if found else []
