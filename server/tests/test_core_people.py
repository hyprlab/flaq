"""People: profiles, handles, avatars, status, away and do-not-disturb."""

import io
from datetime import timedelta

from PIL import Image

from flaq import people_status
from flaq.models import User, db, utcnow

from .core_support import Person, drain, listen, query, register, team


def image_bytes(fmt: str = "PNG", size=(400, 300)) -> bytes:
    out = io.BytesIO()
    Image.new("RGB", size, (200, 30, 90)).save(out, fmt)
    return out.getvalue()


def send_avatar(person, data: bytes, name: str = "me.png"):
    return person.call("POST", "/api/v1/me/avatar", data={"file": (io.BytesIO(data), name)})


def test_profile_fields(app):
    ada, grace = team(app)
    inbox = listen(app, grace.id)
    body = {"name": "  Ada Lovelace ", "title": "Analyst", "handle": "@Countess", "timezone": "Europe/London"}
    user = ada.ok("PATCH", "/api/v1/me", body)["user"]
    assert (user["name"], user["title"], user["handle"], user["timezone"]) == (
        "Ada Lovelace",
        "Analyst",
        "countess",
        "Europe/London",
    )
    assert drain(inbox)[-1]["type"] == "user.updated"
    assert ada.ok("GET", f"/api/v1/users/{ada.id}")["user"]["display_name"] == "Ada Lovelace"
    ada.refused("GET", "/api/v1/users/999", status=404)


def test_handles_are_checked(app):
    ada, grace = team(app)
    assert "lower-case letters" in ada.refused("PATCH", "/api/v1/me", {"handle": "no spaces"})
    assert "lower-case letters" in ada.refused("PATCH", "/api/v1/me", {"handle": "x" * 41})
    assert ada.refused("PATCH", "/api/v1/me", {"handle": "grace"}, 409) == "@grace is taken."
    for reserved in ("channel", "here", "everyone"):
        assert ada.refused("PATCH", "/api/v1/me", {"handle": reserved}, 409) == f"@{reserved} is taken."
    assert ada.ok("PATCH", "/api/v1/me", {"handle": "ada"})["user"]["handle"] == "ada"  # her own


def test_new_accounts_never_get_a_reserved_or_taken_handle(app):
    team(app, 1)
    for email in ("channel@example.com", "here@example.org", "ada@example.org"):
        register(Person(app, email, "Someone"))
    handles = sorted(u.handle for u in query(app, User))
    assert handles == ["ada", "ada2", "channel2", "here2"]


def test_avatar_becomes_a_square_webp(app):
    ada, _grace = team(app)
    user = None
    for fmt in ("PNG", "JPEG", "GIF", "WEBP"):
        resp = send_avatar(ada, image_bytes(fmt))
        assert resp.status_code == 200, resp.get_data(as_text=True)
        user = resp.get_json()["user"]
    assert user["avatar_url"].endswith("?v=4")
    served = ada.client.get(user["avatar_url"])
    assert served.mimetype == "image/webp" and "immutable" in served.headers["Cache-Control"]
    assert Image.open(io.BytesIO(served.data)).size == (256, 256)
    assert ada.ok("DELETE", "/api/v1/me/avatar")["user"]["avatar_url"] is None
    assert ada.client.get(f"/api/v1/users/{ada.id}/avatar").status_code == 404


def test_bad_avatars_are_refused(app):
    ada, _grace = team(app)
    readable = "That is not an image Flaq can read. Try a PNG, JPEG, GIF or WebP."
    for data in (b"not an image", image_bytes("PNG", (800, 800))[:300]):
        resp = send_avatar(ada, data)
        assert resp.status_code == 400 and resp.get_json()["error"] == readable
    assert send_avatar(ada, b"").get_json()["error"] == "Choose an image of up to 10 MB."
    assert ada.call("POST", "/api/v1/me/avatar", data={}).status_code == 400


def test_status_with_expiry(app):
    ada, grace = team(app)
    inbox = listen(app, grace.id)
    user = ada.ok("PUT", "/api/v1/me/status", {"emoji": "🌴", "text": " Away " + "x" * 200, "minutes": 30})[
        "user"
    ]
    assert user["status"]["emoji"] == "🌴" and len(user["status"]["text"]) == 100
    assert user["status"]["expires_at"]
    assert drain(inbox)[-1]["user"]["status"]["emoji"] == "🌴"
    assert (
        ada.refused("PUT", "/api/v1/me/status", {"emoji": "x", "minutes": -1})
        == "Choose when the status clears."
    )
    assert (
        ada.refused("PUT", "/api/v1/me/status", {"emoji": "x", "minutes": "5"})
        == "Choose when the status clears."
    )
    with app.app_context():
        db.session.get(User, ada.id).status_expires_at = utcnow() - timedelta(seconds=1)
        db.session.commit()
        # Past its time it reads as cleared before the worker gets to it.
        assert ada.ok("GET", "/api/v1/me")["user"]["status"] == {"emoji": "", "text": "", "expires_at": None}
        assert people_status.expire_statuses() == 1
        assert people_status.expire_statuses() == 0
    assert drain(inbox)[-1]["user"]["id"] == ada.id
    (row,) = query(app, User, id=ada.id)
    assert (row.status_emoji, row.status_text, row.status_expires_at) == ("", "", None)


def test_status_without_expiry_stays(app):
    (ada,) = team(app, 1)
    ada.ok("PUT", "/api/v1/me/status", {"emoji": ":coffee:", "text": "Break"})
    with app.app_context():
        assert people_status.expire_statuses() == 0
    assert ada.ok("GET", "/api/v1/me")["user"]["status"]["text"] == "Break"


def test_away_announces_presence(app):
    ada, grace = team(app)
    app.extensions["broker"].touch([ada.id])
    inbox = listen(app, grace.id)
    assert ada.ok("PUT", "/api/v1/me/away", {"away": True})["user"]["away"] is True
    assert {"type": "presence", "user_id": ada.id, "presence": "away", "status": "idle"} in drain(inbox)
    assert ada.ok("GET", "/api/v1/presence") == {"active": [], "status": {str(ada.id): "idle"}}
    ada.ok("PUT", "/api/v1/me/away", {"away": False})
    assert {"type": "presence", "user_id": ada.id, "presence": "active", "status": "online"} in drain(inbox)
    assert ada.ok("GET", "/api/v1/presence") == {"active": [ada.id], "status": {str(ada.id): "online"}}


def test_presence_choices(app):
    ada, grace = team(app)
    app.extensions["broker"].touch([ada.id])
    inbox = listen(app, grace.id)
    assert ada.ok("PUT", "/api/v1/me/presence", {"presence": "dnd"})["user"]["presence"] == "dnd"
    assert {"type": "presence", "user_id": ada.id, "presence": "active", "status": "dnd"} in drain(inbox)
    ada.ok("PUT", "/api/v1/me/presence", {"presence": "invisible"})
    assert {"type": "presence", "user_id": ada.id, "presence": "away", "status": "offline"} in drain(inbox)
    assert grace.ok("GET", "/api/v1/presence") == {"active": [], "status": {}}
    # Others never learn that someone is invisible rather than gone.
    assert "presence" not in grace.ok("GET", f"/api/v1/users/{ada.id}")["user"]
    assert "online, idle" in ada.refused("PUT", "/api/v1/me/presence", {"presence": "busy"})
    app.extensions["broker"].set_idle(ada.id, True)
    ada.ok("PUT", "/api/v1/me/presence", {"presence": "online"})
    assert grace.ok("GET", "/api/v1/presence")["status"] == {str(ada.id): "idle"}


def test_dnd_bounds(app):
    (ada,) = team(app, 1)
    week = 7 * 24 * 60
    assert ada.ok("PUT", "/api/v1/me/dnd", {"minutes": week})["user"]["dnd_until"]
    assert "up to a week" in ada.refused("PUT", "/api/v1/me/dnd", {"minutes": week + 1})
    assert "up to a week" in ada.refused("PUT", "/api/v1/me/dnd", {"minutes": -5})
    assert ada.refused("PUT", "/api/v1/me/dnd", {"minutes": "10"}) == "Choose for how long."
    assert ada.ok("PUT", "/api/v1/me/dnd", {"minutes": None})["user"]["dnd_until"] is None
    assert ada.ok("PUT", "/api/v1/me/dnd", {"minutes": 0})["user"]["dnd_until"] is None


def test_directory_hides_deactivated_people(app):
    ada, grace = team(app)
    ada.ok("POST", f"/admin/users/{grace.id}/active", {"active": False})
    assert [u["id"] for u in ada.ok("GET", "/api/v1/users")["users"]] == [ada.id]
    everyone = ada.ok("GET", "/api/v1/users?deactivated=1")["users"]
    assert [(u["id"], u["is_active"]) for u in everyone] == [(ada.id, True), (grace.id, False)]
