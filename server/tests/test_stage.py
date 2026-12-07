"""Stage channels: the audience listens, raises a hand, and is invited up
by a moderator; LiveKit's permissions follow."""

from .call_support import claims, join, people_in, voice_channel
from .core_support import team


def test_the_audience_listens_and_moderators_speak(app, livekit):
    ada, grace = team(app)
    talk = voice_channel(ada, "talk", kind="stage")
    assert claims(app, join(ada, talk["id"])["token"])["video"]["canPublishSources"][0] == "microphone"
    heard = claims(app, join(grace, talk["id"])["token"])["video"]
    assert heard["canPublishSources"] == [] and heard["canPublish"] is False
    states = {s["user_id"]: s for s in ada.ok("GET", "/api/v1/bootstrap")["calls"][0]["voice_states"]}
    assert not states[ada.id]["suppress"] and states[grace.id]["suppress"]
    assert people_in(ada, talk["id"]) == [ada.id, grace.id]


def test_a_raised_hand_and_an_invitation_up(app, livekit):
    ada, grace = team(app)
    talk = voice_channel(ada, "talk", kind="stage")
    join(ada, talk["id"])
    join(grace, talk["id"])
    grace.ok("POST", f"/api/v1/calls/{talk['id']}/hand", {"raised": True})
    state = lambda who: next(  # noqa: E731
        s for s in ada.ok("GET", "/api/v1/bootstrap")["calls"][0]["voice_states"] if s["user_id"] == who
    )
    assert state(grace.id)["request_to_speak_at"]
    url = f"/api/v1/calls/{talk['id']}/speakers/{grace.id}"
    assert "moderators" in grace.refused("PATCH", url, {"speaker": True}, 403)
    ada.ok("PATCH", url, {"speaker": True})
    assert not state(grace.id)["suppress"] and not state(grace.id)["request_to_speak_at"]
    method, payload = livekit[-1]
    assert method == "UpdateParticipant" and "microphone" in payload["permission"]["canPublishSources"]
    grace.ok("PATCH", url, {"speaker": False})  # anyone may step down
    assert state(grace.id)["suppress"] and livekit[-1][1]["permission"]["canPublishSources"] == []


def test_hands_and_speakers_belong_to_stages(app, livekit):
    ada, _ = team(app)
    lounge = voice_channel(ada)
    join(ada, lounge["id"])
    assert (
        ada.refused("POST", f"/api/v1/calls/{lounge['id']}/hand", {"raised": True}, 404)
        == "They're not on this stage."
    )
