"""What the server says about itself: its name and icon, set by an admin and
read by anyone; its id, from its key; whether it takes new accounts; and
/.well-known/flaq, which tells an app this is a Messaging Server."""

import io

from .core_support import team
from .test_core_people import image_bytes


def send_icon(person, data: bytes):
    return person.call("POST", "/admin/server/icon", data={"file": (io.BytesIO(data), "icon.png")})


def test_the_name_starts_as_the_apps_and_there_is_no_icon(app):
    (ada,) = team(app, 1)
    server = ada.ok("GET", "/api/v1/server")["server"]
    assert (server["name"], server["icon_url"], server["registration"]) == ("Flaq", None, "open")
    assert server["version"] == app.test_client().get("/healthz").get_json()["version"]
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
    assert "is not an image" in send_icon(ada, b"not an image").get_json()["error"]


def test_the_well_known_answer(app):
    (ada,) = team(app, 1)
    known = app.test_client().get("/.well-known/flaq").get_json()
    assert known == {"kind": "server", **ada.ok("GET", "/api/v1/server")["server"]}
    ada.ok("POST", "/admin/registration", {"open": False})
    assert app.test_client().get("/.well-known/flaq").get_json()["registration"] == "closed"


def test_the_id_comes_from_the_key_and_keeps(app):
    import base64
    import hashlib
    import os
    from pathlib import Path

    from cryptography.hazmat.primitives import serialization

    from flaq import serverkey

    (ada,) = team(app, 1)
    first = ada.ok("GET", "/api/v1/server")["server"]["id"]
    assert len(first) == 26 and first == first.lower()
    with app.app_context():
        path = os.path.join(app.config["DATA_DIR"], serverkey.KEY_FILE)
        assert os.stat(path).st_mode & 0o777 == 0o600
        spki = serverkey.public_spki()
        loaded = serialization.load_pem_private_key(Path(path).read_bytes(), password=None)
        assert (
            loaded.public_key().public_bytes(
                serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo
            )
            == spki
        )
    digest = base64.b32encode(hashlib.sha256(spki).digest()[:16]).decode().rstrip("=").lower()
    assert first == digest
    serverkey._load.cache_clear()
    assert ada.ok("GET", "/api/v1/server")["server"]["id"] == first


def test_a_new_name_or_icon_is_published_to_every_app(app, post, admin):
    from .core_support import drain, listen

    conn = listen(app, 1)
    drain(conn)
    post("/admin/server/name", {"name": "The Lovelace house"})
    told = [e for e in drain(conn) if e["type"] == "server.updated"]
    assert told and told[0]["server"]["name"] == "The Lovelace house"
