"""Custom emoji: adding, the rules for names and images, who may remove one,
serving the image, and the bootstrap's list."""

import io
import json

import pytest
from PIL import Image

from .conftest import token_for


def png(size=(300, 200), color=(200, 40, 90, 255)) -> bytes:
    out = io.BytesIO()
    Image.new("RGBA", size, color).save(out, "PNG")
    return out.getvalue()


def gif(frames=3, size=(200, 200)) -> bytes:
    images = [Image.new("RGB", size, (i * 80, 20, 200)) for i in range(frames)]
    out = io.BytesIO()
    images[0].save(out, "GIF", save_all=True, append_images=images[1:], duration=80, loop=0)
    return out.getvalue()


@pytest.fixture()
def grace(app, admin):
    """A second, non-admin account, signed in on its own client."""
    other = app.test_client()
    token = token_for(other)
    form = {"_csrf": token, "name": "Grace", "username": "grace@example.com"}
    resp = other.post("/register", data={**form, "password": "password1", "confirm": "password1"})
    assert resp.status_code == 302
    return other, token


@pytest.fixture()
def add(client, csrf, admin):
    def send(name, data=None, who=None, token=None):
        form = {"name": name}
        if data is not False:
            form["image"] = (io.BytesIO(data or png()), "emoji.png")
        return (who or client).post(
            "/api/v1/emoji", data=form, headers={"X-CSRF": token or csrf}, content_type="multipart/form-data"
        )

    return send


def test_add_lists_and_serves_the_image(client, add):
    resp = add("partyparrot")
    assert resp.status_code == 201, resp.get_json()
    made = resp.get_json()["emoji"]
    assert made["name"] == "partyparrot"
    assert made["url"].startswith("/emoji/partyparrot?v=")
    listed = client.get("/api/v1/emoji").get_json()["emoji"]
    assert [e["name"] for e in listed] == ["partyparrot"]

    img = client.get(made["url"])
    assert img.status_code == 200
    assert img.mimetype == "image/webp"
    assert "immutable" in img.headers["Cache-Control"]
    picture = Image.open(io.BytesIO(img.data))
    assert max(picture.size) == 128
    assert picture.size == (128, 85)


def test_animated_gifs_stay_animated(client, add):
    made = add("blink", gif()).get_json()["emoji"]
    picture = Image.open(io.BytesIO(client.get(made["url"]).data))
    assert picture.is_animated
    assert picture.n_frames == 3
    assert max(picture.size) <= 128


def test_names_are_checked(add):
    assert add(":Shipit:").status_code == 201  # colons and case are forgiven
    cases = {
        "": "Give the emoji a name.",
        "no spaces": "Names use lower case letters",
        "x" * 65: "Names use lower case letters",
        "tada": ":tada: is already a standard emoji",
        "+1": ":+1: is already a standard emoji",
        "shipit": "There is already a custom emoji called :shipit:",
    }
    for name, error in cases.items():
        resp = add(name)
        assert resp.status_code == 400, name
        assert resp.get_json()["error"].startswith(error), name


def test_images_are_checked(add):
    missing = add("nothing", False)
    assert missing.status_code == 400
    assert missing.get_json()["error"] == "Choose an image for the emoji."
    junk = add("junk", b"not an image at all")
    assert junk.status_code == 400
    assert "isn't an image" in junk.get_json()["error"]


def test_only_the_adder_or_an_admin_removes_one(client, csrf, add, grace):
    other, token = grace
    mine = add("adas", who=client)
    theirs = add("others", who=other, token=token)
    assert mine.status_code == theirs.status_code == 201

    refused = other.delete("/api/v1/emoji/adas", headers={"X-CSRF": token})
    assert refused.status_code == 403
    assert "Only the person who added" in refused.get_json()["error"]

    assert other.delete("/api/v1/emoji/others", headers={"X-CSRF": token}).status_code == 200
    add("others2", who=other, token=token)
    assert client.delete("/api/v1/emoji/others2", headers={"X-CSRF": csrf}).status_code == 200
    assert client.delete("/api/v1/emoji/gone", headers={"X-CSRF": csrf}).status_code == 404
    assert [e["name"] for e in client.get("/api/v1/emoji").get_json()["emoji"]] == ["adas"]
    assert client.get("/emoji/others").status_code == 404


def test_changes_are_announced_to_everyone(app, client, csrf, add, monkeypatch):
    seen = []
    broker = app.extensions["broker"]
    monkeypatch.setattr(broker, "publish", lambda ids, event: seen.append((ids, event)))
    add("wave2")
    client.delete("/api/v1/emoji/wave2", headers={"X-CSRF": csrf})
    assert seen == [(None, {"type": "emoji.changed"})] * 2


def test_the_bootstrap_carries_custom_emoji(client, add):
    add("blobcat")
    boot = client.get("/api/v1/bootstrap").get_json()
    assert [(e["name"], e["url"].split("?")[0]) for e in boot["custom_emoji"]] == [
        ("blobcat", "/emoji/blobcat")
    ]


def test_signed_out_people_see_nothing(app, add):
    add("secret")
    stranger = app.test_client()
    assert stranger.get("/emoji/secret").status_code != 200
    assert stranger.get("/api/v1/emoji", headers={"X-CSRF": "x"}).status_code == 401


def test_the_standard_set_is_well_formed():
    from pathlib import Path

    path = Path(__file__).resolve().parent.parent / "tack" / "static" / "emoji" / "emoji.json"
    data = json.loads(path.read_text(encoding="utf-8"))
    labels = [g[1] for g in data["groups"]]
    assert labels[0] == "Smileys & People" and labels[-1] == "Flags"
    codes = {code: entry[0] for g in data["groups"] for entry in g[2] for code in entry[2]}
    assert codes["thumbsup"] == codes["+1"] == "👍"
    assert codes["tada"] == "🎉" and codes["white_check_mark"] == "✅" and codes["joy"] == "😂"
