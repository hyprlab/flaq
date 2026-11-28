"""Settings > Profile and Devices through the API the web client uses: PATCH
/api/v1/me, the avatar, and the signed-in apps."""

import io

import pytest

from flaq import events
from flaq.models import ApiToken, User

from .conftest import auth_for


@pytest.fixture()
def published(monkeypatch):
    """Every event published, as (user_ids, event)."""
    seen = []
    monkeypatch.setattr(events, "publish", lambda ids, event: seen.append((ids, event)))
    return seen


@pytest.fixture()
def send(client, csrf):
    def call(method, url, body=None, **kw):
        return getattr(client, method)(url, json=body, headers={"X-CSRF": csrf}, **kw)

    return call


def me(app) -> User:
    with app.app_context():
        return User.query.filter_by(username="admin@example.com").one()


def test_a_profile_change_answers_with_the_record(send, admin):
    resp = send("patch", "/api/v1/me", {"name": "Ada Lovelace", "title": "  Analyst  ", "handle": "@Ada"})
    user = resp.get_json()["user"]
    assert resp.status_code == 200
    assert (user["name"], user["title"], user["handle"]) == ("Ada Lovelace", "Analyst", "ada")
    assert user["email"] == "admin@example.com" and "enter_sends" in user


def test_a_profile_change_is_published_to_everyone(app, send, admin, published):
    send("patch", "/api/v1/me", {"title": "Analyst"})
    ids, event = published[-1]
    assert ids is None and event["type"] == "user.updated"
    assert event["user"]["title"] == "Analyst" and "email" not in event["user"]


@pytest.mark.parametrize("handle", ["", "a b", "-ada", "x" * 41, "ada!", None])
def test_usernames_are_checked(app, send, admin, handle):
    resp = send("patch", "/api/v1/me", {"handle": handle})
    assert resp.status_code == 400
    assert resp.get_json()["error"].startswith("Usernames use lower-case letters")
    assert me(app).handle == "admin"


@pytest.mark.parametrize("handle", ["channel", "here", "everyone"])
def test_group_mentions_cant_be_usernames(send, admin, handle):
    resp = send("patch", "/api/v1/me", {"handle": handle})
    assert resp.status_code == 409 and resp.get_json() == {"error": f"@{handle} is taken."}


def test_a_username_in_use_is_taken(app, send, second_user):
    resp = send("patch", "/api/v1/me", {"handle": "other"})
    assert resp.status_code == 409 and resp.get_json() == {"error": "@other is taken."}
    # Keeping one's own is no clash.
    assert send("patch", "/api/v1/me", {"handle": "admin"}).status_code == 200


def test_a_refusal_saves_nothing(app, send, admin):
    resp = send("patch", "/api/v1/me", {"name": "Changed", "handle": "bad handle"})
    assert resp.status_code == 400
    assert me(app).name == "Ada"


@pytest.mark.parametrize("zone, stored", [("Europe/Paris", "Europe/Paris"), ("", ""), ("  ", "")])
def test_time_zones(app, send, admin, zone, stored):
    assert send("patch", "/api/v1/me", {"timezone": zone}).status_code == 200
    assert me(app).timezone == stored


@pytest.mark.parametrize("zone", ["Mars/Olympus", "../etc", 5])
def test_an_unknown_time_zone_is_refused(app, send, admin, zone):
    resp = send("patch", "/api/v1/me", {"timezone": zone})
    if zone == 5:  # not a string: read as "not set"
        assert resp.status_code == 200
        return
    assert resp.status_code == 400 and resp.get_json() == {"error": "Choose a time zone from the list."}


def test_the_profile_section_renders_the_record(client, send, admin):
    send("patch", "/api/v1/me", {"title": "Analyst", "timezone": "Asia/Tokyo"})
    html = client.get("/app").data.decode()
    assert 'id="profile-name" maxlength="120" autocomplete="name" required value="Ada"' in html
    assert 'value="admin"' in html and 'value="Analyst"' in html
    assert 'data-saved="Asia/Tokyo"' in html
    assert 'id="profile-email" type="email" value="admin@example.com" readonly' in html


# ———— the photo ————


def png(size=(40, 20)) -> io.BytesIO:
    from PIL import Image

    out = io.BytesIO()
    Image.new("RGB", size, (200, 30, 30)).save(out, "PNG")
    out.seek(0)
    return out


def test_uploading_and_removing_a_photo(app, client, csrf, admin, published):
    resp = client.post("/api/v1/me/avatar", data={"file": (png(), "me.png")}, headers={"X-CSRF": csrf})
    user = resp.get_json()["user"]
    assert resp.status_code == 200 and user["avatar_url"].endswith("?v=1")
    assert published[-1][1]["user"]["avatar_url"] == user["avatar_url"]
    face = client.get(user["avatar_url"])
    assert face.mimetype == "image/webp"
    from PIL import Image

    assert Image.open(io.BytesIO(face.data)).size == (256, 256)

    gone = client.delete("/api/v1/me/avatar", headers={"X-CSRF": csrf}).get_json()["user"]
    assert gone["avatar_url"] is None
    assert me(app).avatar is None and me(app).avatar_version == 2


def test_a_file_that_isnt_an_image_is_refused(client, csrf, admin):
    resp = client.post(
        "/api/v1/me/avatar", data={"file": (io.BytesIO(b"not a picture"), "x.png")}, headers={"X-CSRF": csrf}
    )
    assert resp.status_code == 400
    assert resp.get_json() == {"error": "That isn't an image Flaq can read. Try a PNG, JPEG, GIF or WebP."}


def test_an_upload_with_no_file_is_refused(client, csrf, admin):
    resp = client.post("/api/v1/me/avatar", data={}, headers={"X-CSRF": csrf})
    assert resp.status_code == 400 and resp.get_json() == {"error": "Choose an image of up to 10 MB."}


# ———— devices ————


def sign_in_app(client, device: str, email="admin@example.com") -> str:
    auth = auth_for(client.application, email)
    resp = client.post("/api/v1/auth/token", json={"email": email, "auth": auth, "device": device})
    assert resp.status_code == 201
    return resp.get_json()["token"]


def test_devices_are_listed_and_signed_out(app, client, send, admin):
    phone = sign_in_app(app.test_client(), "Pixel 9")
    sign_in_app(app.test_client(), "Laptop")
    tokens = send("get", "/api/v1/auth/tokens").get_json()["tokens"]
    assert [t["name"] for t in tokens] == ["Laptop", "Pixel 9"]
    assert set(tokens[0]) == {"id", "name", "created_at", "last_used_at", "current"}

    pixel = tokens[1]["id"]
    assert send("delete", f"/api/v1/auth/tokens/{pixel}").get_json() == {"ok": True}
    assert [t["name"] for t in send("get", "/api/v1/auth/tokens").get_json()["tokens"]] == ["Laptop"]
    stranger = app.test_client()
    assert stranger.get("/api/v1/me", headers={"Authorization": f"Bearer {phone}"}).status_code == 401


def test_someone_elses_device_cant_be_signed_out(app, send, second_user):
    sign_in_app(app.test_client(), "Theirs", email="other@example.com")
    with app.app_context():
        theirs = ApiToken.query.one().id
    send("delete", f"/api/v1/auth/tokens/{theirs}")
    with app.app_context():
        assert ApiToken.query.count() == 1


def test_the_devices_section_is_in_settings(client, admin):
    html = client.get("/app").data.decode()
    assert 'data-section="devices"' in html and 'id="device-list"' in html
    assert "desktop and phone apps signed in to your account" in html
