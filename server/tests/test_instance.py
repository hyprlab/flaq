"""The server's own name and icon: set by an admin, read by anyone, and in
the bootstrap the apps start from."""

import io

from .core_support import team
from .test_core_people import image_bytes


def send_icon(person, data: bytes):
    return person.call("POST", "/admin/server/icon", data={"file": (io.BytesIO(data), "icon.png")})


def test_the_name_starts_as_the_apps_and_there_is_no_icon(app):
    (ada,) = team(app, 1)
    assert ada.ok("GET", "/api/v1/server")["server"] == {"name": "Flaq", "icon_url": None}
    assert ada.ok("GET", "/api/v1/bootstrap")["server"]["name"] == "Flaq"


def test_an_admin_names_the_server(app):
    ada, grace = team(app)
    assert (
        ada.ok("POST", "/admin/server/name", {"name": "  The   Workshop "})["server"]["name"]
        == "The Workshop"
    )
    assert (
        app.test_client().get("/api/v1/server").get_json()["server"]["name"] == "The Workshop"
    )  # signed out too
    assert grace.call("POST", "/admin/server/name", {"name": "Mine"}).status_code == 403
    assert "at most 60" in ada.call("POST", "/admin/server/name", {"name": "x" * 61}).get_json()["error"]
    assert ada.call("POST", "/admin/server/name", {"name": "  "}).status_code == 400


def test_an_admin_sets_and_removes_the_icon(app):
    (ada,) = team(app, 1)
    url = send_icon(ada, image_bytes()).get_json()["server"]["icon_url"]
    icon = app.test_client().get(url)
    assert icon.status_code == 200 and icon.mimetype == "image/webp"
    again = send_icon(ada, image_bytes(size=(50, 80))).get_json()["server"]["icon_url"]
    assert again != url  # a new address, so caches take the new icon
    assert ada.ok("GET", "/api/v1/bootstrap")["server"]["icon_url"] == again
    assert ada.ok("DELETE", "/admin/server/icon")["server"]["icon_url"] is None
    assert app.test_client().get(url).status_code == 404


def test_an_icon_must_be_an_image(app):
    (ada,) = team(app, 1)
    assert "isn't an image" in send_icon(ada, b"not an image").get_json()["error"]
