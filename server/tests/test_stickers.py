"""Stickers: adding, serving at sticker size, who may remove one, and the
bootstrap's list."""

import io

import pytest
from PIL import Image

from .test_emoji import gif, png


@pytest.fixture()
def add(client, csrf, admin):
    def send(name, data=None, who=None, token=None):
        form = {"name": name}
        if data is not False:
            form["image"] = (io.BytesIO(data or png((800, 400))), "sticker.png")
        return (who or client).post(
            "/api/v1/stickers",
            data=form,
            headers={"X-CSRF": token or csrf},
            content_type="multipart/form-data",
        )

    return send


def test_add_lists_and_serves_at_sticker_size(client, add):
    resp = add("  Big   wave ")
    assert resp.status_code == 201, resp.get_json()
    made = resp.get_json()["sticker"]
    assert made["name"] == "Big wave" and made["url"].startswith(f"/stickers/{made['id']}?v=")
    assert [s["id"] for s in client.get("/api/v1/stickers").get_json()["stickers"]] == [made["id"]]
    assert [s["id"] for s in client.get("/api/v1/bootstrap").get_json()["stickers"]] == [made["id"]]
    img = client.get(made["url"])
    assert img.mimetype == "image/webp" and Image.open(io.BytesIO(img.data)).size == (320, 160)
    animated = add("dance", gif()).get_json()["sticker"]
    assert getattr(Image.open(io.BytesIO(client.get(animated["url"]).data)), "n_frames", 1) == 3


def test_what_a_sticker_may_be(add):
    assert add("x").status_code == 400
    assert add("y" * 31).status_code == 400
    assert add("no image", False).status_code == 400
    assert add("not a picture", b"hello").status_code == 400


def test_only_the_adder_or_an_admin_removes_one(client, csrf, add, second_user):
    other, other_csrf = second_user
    made = add("mine").get_json()["sticker"]
    resp = other.delete(f"/api/v1/stickers/{made['id']}", headers={"X-CSRF": other_csrf})
    assert resp.status_code == 403
    theirs = add("theirs", who=other, token=other_csrf).get_json()["sticker"]
    assert client.delete(f"/api/v1/stickers/{theirs['id']}", headers={"X-CSRF": csrf}).status_code == 200
    assert client.get(f"/stickers/{theirs['id']}").status_code == 404
