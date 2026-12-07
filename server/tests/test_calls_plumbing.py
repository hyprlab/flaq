"""The plumbing under calls: LiveKit's configuration, its RoomService calls
and tokens, the /rtc relay, the tidying the heartbeat does, and the
refusals the routes give."""

import time

import pytest
import requests

from flaq import livekit_api, rtc_proxy

from .call_support import join, participant, people_in, voice_channel, webhook
from .core_support import team


class Answer:
    def __init__(self, status: int, body=None):
        self.status_code, self.body, self.text = status, body or {}, "nope"
        self.content, self.headers = b"ok", {"Content-Type": "text/plain"}

    def json(self):
        return self.body


def test_livekit_is_configured_from_the_environment(tmp_path, monkeypatch):
    monkeypatch.setenv("CALL_UDP_PORT", "7892")
    monkeypatch.delenv("CALL_PUBLIC_IP", raising=False)
    found = livekit_api.config_yaml(tmp_path)
    key, secret = livekit_api.credentials(tmp_path)
    assert f"  {key}: {secret}" in found and "udp_port: 7892" in found and "use_external_ip: true" in found
    monkeypatch.setenv("CALL_PUBLIC_IP", "203.0.113.5")
    monkeypatch.setenv("DATA_DIR", str(tmp_path))
    livekit_api.write_config(str(tmp_path / "livekit.yaml"))
    written = (tmp_path / "livekit.yaml").read_text()
    assert 'node_ip: "203.0.113.5"' in written and "use_external_ip: false" in written
    assert livekit_api.credentials(tmp_path) == (key, secret)  # made once


def test_tokens_that_are_forged_or_old_are_refused(app, admin):
    with app.app_context():
        key, secret = livekit_api.credentials()
        good = livekit_api.jwt({"iss": key, "exp": time.time() + 60}, secret)
        assert livekit_api.read_jwt(good, secret)["iss"] == key
        assert livekit_api.read_jwt(good, "other") is None
        assert livekit_api.read_jwt("not a token", secret) is None
        assert livekit_api.read_jwt(livekit_api.jwt({"exp": 1}, secret), secret) is None
    resp = webhook(app, app.test_client(), {"event": "x"})
    assert resp.status_code == 200


def test_room_service_calls_are_best_effort(app, monkeypatch):
    asked = []

    def post(url, json, headers, timeout):
        asked.append((url, json, headers["Authorization"]))
        return answers.pop(0)

    answers = [Answer(200, {"done": True}), Answer(404), Answer(500)]
    monkeypatch.setattr(requests, "post", post)
    with app.test_request_context():
        assert livekit_api.room_service("ListRooms", {}) == {"done": True}
        livekit_api.remove(3, "1:abc")
        livekit_api.set_permission(3, "1:abc", ["microphone"], True)
        assert asked[1][0].endswith("/twirp/livekit.RoomService/RemoveParticipant")
        assert asked[1][1] == {"room": "conv-3", "identity": "1:abc"}
        claims = livekit_api.read_jwt(asked[0][2].removeprefix("Bearer "), livekit_api.credentials()[1])
        assert claims["video"]["roomAdmin"] is True

        def broken(*args, **kwargs):
            raise requests.ConnectionError("down")

        monkeypatch.setattr(requests, "post", broken)
        assert livekit_api.room_service("ListRooms", {}) is None
        app.config["CALLS"] = False
        assert livekit_api.room_service("ListRooms", {}) is None


class Socket:
    """One end of a relayed WebSocket: what it will receive, what it was sent."""

    def __init__(self, incoming):
        self.incoming, self.sent, self.closed = list(incoming), [], False

    def receive(self):
        if not self.incoming:
            raise rtc_proxy.ConnectionClosed(1000, "")
        return self.incoming.pop(0)

    def send(self, data):
        self.sent.append(data)

    def close(self, *args):
        self.closed = True


def test_the_relay_passes_both_ways_and_closes_both(app, monkeypatch):
    upstream = Socket([b"from livekit"])
    opened = []

    def connect(url, headers, max_message_size):
        opened.append((url, headers))
        return upstream

    monkeypatch.setattr(rtc_proxy.Client, "connect", connect)
    client = Socket([None, b"from the app"])
    path = "/rtc?access_token=abc"
    with app.test_request_context(path, headers={"Authorization": "Bearer abc"}):
        rtc_proxy._relay(client, "/rtc")
    time.sleep(0.1)
    assert opened == [("ws://127.0.0.1:7880/rtc?access_token=abc", {"Authorization": "Bearer abc"})]
    assert upstream.sent == [b"from the app"] and client.sent == [b"from livekit"]
    assert upstream.closed and client.closed


def test_the_relay_says_when_calls_are_off_or_livekit_is_down(app, monkeypatch):
    def down(*args, **kwargs):
        raise OSError("refused")

    monkeypatch.setattr(rtc_proxy.Client, "connect", down)
    client = Socket([])
    with app.test_request_context("/rtc"):
        rtc_proxy._relay(client, "/rtc")
        assert client.closed
        app.config["CALLS"] = False
        rtc_proxy._relay(Socket([]), "/rtc")


def test_validate_is_passed_to_livekit(app, client, admin, monkeypatch):
    monkeypatch.setattr(requests, "get", lambda url, params, headers, timeout: Answer(401))
    assert client.get("/rtc/validate?access_token=x").status_code == 401

    def down(*args, **kwargs):
        raise requests.ConnectionError("down")

    monkeypatch.setattr(requests, "get", down)
    assert client.get("/rtc/v1/validate").status_code == 503
    app.config["CALLS"] = False
    assert client.get("/rtc/validate").status_code == 404


def test_a_finished_room_ends_the_call_and_rings_stop(app, livekit):
    from datetime import timedelta

    from flaq import realtime
    from flaq.models import Call, db

    ada, grace = team(app)
    talk = ada.dm(grace)
    me = join(ada, talk["id"])["identity"]
    with app.app_context():
        for call in Call.query.all():
            call.rung_at -= timedelta(minutes=2)
        db.session.commit()
        realtime._calls_tidy()
    assert ada.ok("GET", "/api/v1/bootstrap")["calls"][0]["ringing"] == []
    webhook(app, app.test_client(), participant("participant_joined", me))
    webhook(app, app.test_client(), {"event": "room_finished", "room": {"name": f"conv-{talk['id']}"}})
    webhook(app, app.test_client(), {"event": "room_finished", "room": {"name": "elsewhere"}})
    assert people_in(ada, talk["id"]) == []
    line = ada.history(talk["id"])["messages"][-1]
    assert line["event"]["type"] == "call" and "seconds" in line["event"]


@pytest.mark.parametrize("calls_on", [True, False])
def test_what_the_call_routes_refuse(app, livekit, calls_on):
    ada, grace = team(app)
    lounge = voice_channel(ada)
    app.config["CALLS"] = calls_on
    if not calls_on:
        assert "turned off" in ada.refused("POST", f"/api/v1/calls/{lounge['id']}/join", {}, 403)
        return
    base = f"/api/v1/calls/{lounge['id']}"
    assert ada.refused("POST", f"{base}/leave", {}, 404) == "You're not in this call."
    join(ada, lounge["id"])
    assert ada.refused("GET", f"{base}/key", None, 404) == "There is no key for you yet."
    ada.ok("PATCH", f"{base}/state", {"self_video": True, "self_deaf": True})
    state = ada.ok("GET", "/api/v1/bootstrap")["calls"][0]["voice_states"][0]
    assert state["self_video"] and state["self_deaf"] and not state["self_stream"]
    assert ada.refused("POST", f"{base}/ring", {}, 404) == "There is no call here."
    talk = ada.dm(grace)
    join(grace, talk["id"])
    assert ada.refused("POST", f"/api/v1/calls/{talk['id']}/ring", {}, 403) == "Join the call first."
    ada.ok("PATCH", f"/api/v1/conversations/{lounge['id']}", {"archived": True})
    assert ada.refused("POST", f"{base}/join", {}, 403) == "This channel is archived."


def test_livekit_says_who_is_in_a_room(app, monkeypatch):
    answers = [Answer(200, {"participants": [{"identity": "1:abc"}]}), Answer(404), Answer(500)]
    monkeypatch.setattr(requests, "post", lambda url, json, headers, timeout: answers.pop(0))
    with app.test_request_context():
        assert livekit_api.participants(3) == {"1:abc"}
        assert livekit_api.participants(3) == set()
        assert livekit_api.participants(3) is None


def test_people_livekit_no_longer_has_are_let_go(app, livekit, monkeypatch):
    from datetime import timedelta

    from flaq import call_state
    from flaq.models import VoiceState, db

    ada, grace = team(app)
    lounge = voice_channel(ada)
    kept = join(ada, lounge["id"])["identity"]
    gone = join(grace, lounge["id"])["identity"]
    for who in (kept, gone):
        webhook(app, app.test_client(), participant("participant_joined", who))
    with app.app_context():
        for state in VoiceState.query.all():
            state.joined_at -= timedelta(minutes=2)
        db.session.commit()
        monkeypatch.setattr(livekit_api, "participants", lambda conv_id: None)
        call_state.reconcile()
        assert VoiceState.query.count() == 2, "LiveKit unreachable: nothing changes"
        monkeypatch.setattr(livekit_api, "participants", lambda conv_id: {kept})
        call_state.reconcile()
    assert people_in(ada, lounge["id"]) == [ada.id]
    assert [c["conversation_id"] for c in grace.ok("GET", "/api/v1/calls")["calls"]] == [lounge["id"]]
