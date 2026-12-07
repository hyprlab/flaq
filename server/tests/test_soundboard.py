"""The soundboard: adding, listing and removing sounds, and playing one to
the people in a call."""

import io

from .call_support import join, voice_channel
from .core_support import drain, listen, team

WAV = b"RIFF" + b"\x00" * 60


def add(person, name="ding", data=WAV, mime="audio/wav"):
    files = {"sound": (io.BytesIO(data), "s.wav", mime), "name": name, "emoji": "🔔", "volume": "0.5"}
    return person.call("POST", "/api/v1/soundboard", data=files, content_type="multipart/form-data")


def test_sounds_are_added_listed_and_removed(app):
    ada, grace = team(app)
    made = add(grace)
    assert made.status_code == 201, made.get_json()
    sound = made.get_json()["sound"]
    assert (sound["name"], sound["emoji"], sound["volume"]) == ("ding", "🔔", 0.5)
    assert [s["id"] for s in ada.ok("GET", "/api/v1/bootstrap")["soundboard"]] == [sound["id"]]
    assert ada.call("GET", sound["url"]).data == WAV
    assert add(grace, mime="text/plain").status_code == 400
    assert add(grace, data=b"x" * (512 * 1024 + 1)).status_code == 413
    ada.ok("DELETE", f"/api/v1/soundboard/{sound['id']}")  # an admin may
    assert ada.ok("GET", "/api/v1/soundboard")["sounds"] == []


def test_a_sound_plays_to_the_people_in_the_call(app, livekit):
    ada, grace = team(app)
    lounge = voice_channel(ada)
    join(ada, lounge["id"])
    join(grace, lounge["id"])
    heard = listen(app, grace.id)
    url = f"/api/v1/calls/{lounge['id']}/sound"
    ada.ok("POST", url, {"default": "tada"})
    sound = add(ada).get_json()["sound"]
    ada.ok("POST", url, {"sound_id": sound["id"]})
    played = [e for e in drain(heard) if e["type"] == "call.sound"]
    assert [(e.get("default"), e.get("sound_id")) for e in played] == [("tada", None), (None, sound["id"])]
    assert ada.refused("POST", url, {"default": "airhorn"}, 404) == "That sound does not exist."
    general = ada.channel("general")
    assert "not in this call" in ada.refused(
        "POST", f"/api/v1/calls/{general['id']}/sound", {"default": "ding"}, 404
    )
