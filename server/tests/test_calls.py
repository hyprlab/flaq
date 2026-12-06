"""Calls: joining and leaving, the token LiveKit is given, LiveKit's
webhooks, the call key, and ringing in direct messages."""

from flaq.models import Message

from .call_support import claims, join, participant, people_in, voice_channel, webhook
from .core_support import drain, listen, query, team


def test_joining_a_voice_channel_gives_a_token_for_its_room(app, livekit):
    ada, grace = team(app)
    lounge = voice_channel(ada)
    seen = listen(app, grace.id)
    joined = join(ada, lounge["id"], self_mute=True)
    token = claims(app, joined["token"])
    assert token["sub"] == joined["identity"] and joined["identity"].startswith(f"{ada.id}:")
    assert token["video"]["room"] == f"conv-{lounge['id']}"
    assert token["video"]["canPublishSources"] == [
        "microphone",
        "camera",
        "screen_share",
        "screen_share_audio",
    ]
    (event,) = [e for e in drain(seen) if e["type"] == "call.updated"]
    (state,) = event["call"]["voice_states"]
    assert state["user_id"] == ada.id and state["self_mute"] and not state["mute"]
    assert people_in(grace, lounge["id"]) == [ada.id]


def test_only_voice_channels_and_direct_messages_have_calls(app, livekit):
    ada, grace = team(app)
    general = ada.channel("general")
    assert ada.refused("POST", f"/api/v1/calls/{general['id']}/join") == "This is not a voice channel."
    hidden = voice_channel(ada, "mods", private=True)
    assert grace.call("POST", f"/api/v1/calls/{hidden['id']}/join", {}).status_code == 404
    from flaq import permissions

    lounge = voice_channel(ada)
    deny = permissions.bits("connect")
    rule = {"role_id": everyone(ada), "allow": 0, "deny": deny}
    ada.ok("PUT", f"/api/v1/conversations/{lounge['id']}/overwrites", {"overwrites": [rule]})
    assert "permission" in grace.refused("POST", f"/api/v1/calls/{lounge['id']}/join", {}, 403)


def everyone(person) -> int:
    roles = person.ok("GET", "/api/v1/roles")["roles"]
    return next(r["id"] for r in roles if r["everyone"])


def test_one_call_at_a_time(app, livekit):
    ada, _ = team(app)
    lounge, studio = voice_channel(ada), voice_channel(ada, "studio")
    first = join(ada, lounge["id"])["identity"]
    join(ada, studio["id"])
    assert ("RemoveParticipant", {"room": f"conv-{lounge['id']}", "identity": first}) in livekit
    assert people_in(ada, lounge["id"]) == [] and people_in(ada, studio["id"]) == [ada.id]


def test_webhooks_must_be_signed_and_have_the_last_word(app, livekit):
    ada, grace = team(app)
    lounge = voice_channel(ada)
    old = join(ada, lounge["id"])["identity"]
    new = join(ada, lounge["id"])["identity"]
    join(grace, lounge["id"])
    client = app.test_client()
    assert webhook(app, client, participant("participant_left", new), secret="wrong").status_code == 401
    webhook(app, client, participant("participant_left", old))
    assert people_in(ada, lounge["id"]) == [ada.id, grace.id]
    webhook(app, client, participant("participant_left", new))
    assert people_in(grace, lounge["id"]) == [grace.id]


def test_someone_who_never_reaches_livekit_is_let_go(app, livekit):
    from datetime import timedelta

    from flaq import call_state
    from flaq.models import VoiceState, db

    ada, grace = team(app)
    lounge = voice_channel(ada)
    confirmed = join(ada, lounge["id"])["identity"]
    join(grace, lounge["id"])
    webhook(app, app.test_client(), participant("participant_joined", confirmed))
    with app.app_context():
        for state in VoiceState.query.all():
            state.joined_at -= timedelta(minutes=2)
        db.session.commit()
        call_state.reap()
    assert people_in(ada, lounge["id"]) == [ada.id]


def test_a_call_key_is_for_exactly_the_people_in_the_call(app, livekit):
    ada, grace = team(app)
    lounge = voice_channel(ada)
    join(ada, lounge["id"])
    join(grace, lounge["id"])
    heard = listen(app, grace.id)
    url = f"/api/v1/calls/{lounge['id']}/keys"
    env = {"eph": "AAAA", "iv": "AAAA", "ct": "AAAA", "by": ada.id, "kv": 1, "rv": 1, "sig": "AAAA"}
    assert "changed the call key" in ada.refused("POST", url, {"gen": 2, "keys": {str(ada.id): env}}, 409)
    assert "people in the call" in ada.refused("POST", url, {"gen": 1, "keys": {str(ada.id): env}}, 409)
    forged = {str(ada.id): env, str(grace.id): {**env, "by": grace.id}}
    assert "could not be read" in ada.refused("POST", url, {"gen": 1, "keys": forged})
    stale = {str(ada.id): env, str(grace.id): {**env, "rv": 2}}
    assert "keys changed" in ada.refused("POST", url, {"gen": 1, "keys": stale}, 409)
    both = {str(ada.id): env, str(grace.id): {**env, "ct": "BBBB"}}
    assert ada.ok("POST", url, {"gen": 1, "keys": both}) == {"gen": 1}
    (event,) = [e for e in drain(heard) if e["type"] == "call.key"]
    assert event["gen"] == 1 and event["envelope"]["ct"] == "BBBB"
    assert grace.ok("GET", f"/api/v1/calls/{lounge['id']}/key")["envelope"]["ct"] == "BBBB"
    assert "changed the call key" in grace.refused("POST", url, {"gen": 1, "keys": both}, 409)


def test_a_direct_call_rings_and_leaves_a_line_in_the_history(app, livekit):
    ada, grace, alan = team(app, 3)
    group = ada.dm(grace, alan)
    call = join(ada, group["id"])["call"]
    assert sorted(call["ringing"]) == sorted([grace.id, alan.id])
    grace.ok("POST", f"/api/v1/calls/{group['id']}/decline")
    join(alan, group["id"])
    assert ada.ok("GET", "/api/v1/bootstrap")["calls"][0]["ringing"] == []
    assert ada.ok("POST", f"/api/v1/calls/{group['id']}/ring", {"user_ids": [grace.id]}) == {
        "ringing": [grace.id]
    }
    (line,) = query(app, Message, conversation_id=group["id"], kind="system")
    assert '"type": "call"' in line.event and "seconds" not in line.event
    ada.ok("POST", f"/api/v1/calls/{group['id']}/leave")
    alan.ok("POST", f"/api/v1/calls/{group['id']}/leave")
    (line,) = query(app, Message, conversation_id=group["id"], kind="system")
    assert '"seconds"' in line.event and f"[{ada.id}, {alan.id}]" in line.event


def test_a_full_channel_turns_people_away(app, livekit):
    ada, grace, alan = team(app, 3)
    lounge = voice_channel(ada)
    ada.ok("PATCH", f"/api/v1/conversations/{lounge['id']}", {"user_limit": 1})
    join(grace, lounge["id"])
    assert alan.refused("POST", f"/api/v1/calls/{lounge['id']}/join", {}, 403) == "This channel is full."
    join(ada, lounge["id"])  # Move Members goes past the limit, as on Discord


def test_at_most_twenty_five_cameras_are_on(app, livekit, monkeypatch):
    from flaq import calls

    monkeypatch.setattr(calls, "MOST_CAMERAS", 1)
    ada, grace = team(app)
    lounge = voice_channel(ada)
    join(ada, lounge["id"])
    join(grace, lounge["id"])
    ada.ok("PATCH", f"/api/v1/calls/{lounge['id']}/state", {"self_video": True})
    assert "1 cameras" in grace.refused(
        "PATCH", f"/api/v1/calls/{lounge['id']}/state", {"self_video": True}, 403
    )
    ada.ok("PATCH", f"/api/v1/calls/{lounge['id']}/state", {"self_video": True})  # already on: fine
