"""Server mute and deafen, moving and disconnecting, and a voice channel's
own settings: who may, what LiveKit is told, and the audit log."""

from .call_support import claims, join, people_in, voice_channel
from .core_support import drain, listen, team
from .test_moderation import roles_to


def test_a_server_mute_needs_its_permission_and_holds_across_calls(app, livekit):
    ada, grace, alan = team(app, 3)
    lounge = voice_channel(ada)
    me = join(grace, lounge["id"])["identity"]
    url = f"/api/v1/voice/{grace.id}"
    assert "permission" in alan.refused("PATCH", url, {"mute": True}, 403)
    roles_to(app, ada, alan.id, "mute_members")
    alan.ok("PATCH", url, {"mute": True})
    method, payload = livekit[-1]
    assert method == "UpdateParticipant" and payload["identity"] == me
    assert "microphone" not in payload["permission"]["canPublishSources"]
    state = ada.ok("GET", "/api/v1/bootstrap")["calls"][0]["voice_states"][0]
    assert state["mute"] and not state["deaf"]
    again = claims(app, join(grace, voice_channel(ada, "studio")["id"])["token"])
    assert "microphone" not in again["video"]["canPublishSources"]
    assert "Deafen Members" not in alan.refused("PATCH", url, {"deaf": True}, 403)
    entries = ada.ok("GET", "/api/v1/audit?action=voice.mute")["entries"]
    assert [e["target_id"] for e in entries] == [grace.id]


def test_a_server_deafen_stops_them_hearing(app, livekit):
    ada, grace = team(app)
    lounge = voice_channel(ada)
    join(grace, lounge["id"])
    ada.ok("PATCH", f"/api/v1/voice/{grace.id}", {"deaf": True})
    assert livekit[-1][1]["permission"]["canSubscribe"] is False
    ada.ok("PATCH", f"/api/v1/voice/{grace.id}", {"deaf": False})
    assert livekit[-1][1]["permission"]["canSubscribe"] is True


def test_moving_tells_their_app_where_and_disconnecting_lets_them_go(app, livekit):
    ada, grace = team(app)
    lounge, studio = voice_channel(ada), voice_channel(ada, "studio")
    join(grace, lounge["id"])
    heard = listen(app, grace.id)
    assert "move" not in grace.refused("PATCH", f"/api/v1/voice/{ada.id}", {"channel_id": None}, 404)
    ada.ok("PATCH", f"/api/v1/voice/{grace.id}", {"channel_id": studio["id"]})
    assert {"type": "call.move", "conversation_id": studio["id"]} in drain(heard)
    general = ada.channel("general")
    assert ada.refused("PATCH", f"/api/v1/voice/{grace.id}", {"channel_id": general["id"]}, 404)
    ada.ok("PATCH", f"/api/v1/voice/{grace.id}", {"channel_id": None})
    assert people_in(ada, lounge["id"]) == []
    assert livekit[-1][0] == "RemoveParticipant"


def test_a_voice_channels_settings(app, livekit):
    ada, grace = team(app)
    lounge = voice_channel(ada)
    url = f"/api/v1/conversations/{lounge['id']}"
    assert lounge["bitrate"] == 64 and lounge["user_limit"] == 0 and lounge["video_quality"] == "auto"
    assert ada.refused("PATCH", url, {"bitrate": 500}) == "The bitrate must be between 8 and 384 kbps."
    changed = ada.ok("PATCH", url, {"bitrate": 96, "user_limit": 5, "video_quality": "full"})["conversation"]
    assert (changed["bitrate"], changed["user_limit"], changed["video_quality"]) == (96, 5, "full")
    assert "owner or an admin" in grace.refused("PATCH", url, {"bitrate": 32}, 403)
    assert (
        grace.refused("PATCH", url, {"voice_status": "chilling"}, 403)
        == "Join the channel to set its status."
    )
    join(grace, lounge["id"])
    assert grace.ok("PATCH", url, {"voice_status": "chilling"})["conversation"]["voice_status"] == "chilling"
    assert ada.refused("PATCH", url, {"video_quality": "4k"}) == "Choose a video quality from the list."
    general = ada.channel("general")
    assert "voice" in ada.refused("PATCH", f"/api/v1/conversations/{general['id']}", {"bitrate": 64})
    assert (
        ada.refused("PATCH", "/api/v1/voice/999", {"mute": True}, 404) == "That person is not on this server."
    )


def test_a_kick_takes_them_out_of_the_call(app, livekit):
    ada, grace = team(app)
    lounge = voice_channel(ada)
    join(grace, lounge["id"])
    ada.ok("POST", f"/api/v1/users/{grace.id}/kick", {})
    assert people_in(ada, lounge["id"]) == []


def test_go_live_limits_are_admin_settings(app, livekit):
    (ada,) = team(app, 1)
    limits = ada.ok("GET", "/api/v1/bootstrap")["limits"]
    assert (limits["stream_height"], limits["stream_fps"]) == (2160, 60)
    ada.ok("POST", "/admin/instance", {"max_stream_height": 1080, "max_stream_fps": 30})
    limits = ada.ok("GET", "/api/v1/bootstrap")["limits"]
    assert (limits["stream_height"], limits["stream_fps"]) == (1080, 30)
    assert "frame rate" in ada.refused("POST", "/admin/instance", {"max_stream_fps": 120})
