"""Listing the server on Flaq Connect (connect.py): the console's settings and
invite link, each app's route secret, and what the gate may ask on loopback
(gate_api.py). The protocol itself is tools/flaqproto.py and crates/flaq-proto."""

import json
import os
import sys
import time
from pathlib import Path

import pytest

from flaq.models import User, db

from .conftest import auth_for

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
import flaqcrypto as fc  # noqa: E402
import flaqproto as fp  # noqa: E402


def gate(app, client, path):
    from flaq.gate_api import HEADER, gate_token

    with app.app_context():
        token = gate_token()
    return client.get(path, headers={HEADER: token})


def sign_in(app, email="admin@example.com"):
    body = {"email": email, "auth": auth_for(app, email), "device": "Laptop"}
    resp = app.test_client().post("/api/v1/auth/token", json=body)
    assert resp.status_code == 201
    return resp.get_json()


def test_the_console_offers_connect_only_when_it_is_on(app, client, csrf, admin):
    """Connect is paused in releases (docs/CONNECT.md): FLAQ_CONNECT=1 brings it back."""
    assert 'href="/admin/connect"' in client.get("/admin/people").get_data(as_text=True)
    app.config["FLAQ_CONNECT"] = False
    assert 'href="/admin/connect"' not in client.get("/admin/people").get_data(as_text=True)
    assert client.get("/admin/connect").status_code == 404
    assert client.post("/admin/connect/invite/reset", headers={"X-CSRF": csrf}).status_code == 404


def test_each_app_gets_its_own_route_secret(app, admin):
    first, second = sign_in(app), sign_in(app)
    assert len(fc.b64d(first["route_secret"])) == 32
    assert first["route_secret"] != second["route_secret"] and first["device_id"] != second["device_id"]


def test_the_gate_api_exists_only_for_the_gate(app, client, admin):
    assert client.get("/internal/gate/state").status_code == 404
    assert client.get("/internal/gate/state", headers={"X-Flaq-Gate": "guess"}).status_code == 404
    state = gate(app, client, "/internal/gate/state").get_json()
    assert state["on"] is False and state["access"] == "invite" and state["hosts"] == ["connect.flaq.dev"]
    assert len(fc.b64d(state["invite_secret"])) == 32 and state["invite_epoch"] == 1


def test_the_gate_checks_a_device_proof_with_its_route_secret(app, client, admin):
    signed = sign_in(app)
    found = gate(app, client, f"/internal/gate/device/{signed['device_id']}").get_json()
    assert found["route_secret"] == signed["route_secret"]
    state = gate(app, client, "/internal/gate/state").get_json()
    request, _ = fp.ask(state["id"], "device", fc.b64d(signed["route_secret"]), signed["device_id"])
    assert fp.proven(request, fc.b64d(found["route_secret"]))
    assert gate(app, client, "/internal/gate/device/999").status_code == 404


def test_a_signed_out_or_deactivated_device_is_unknown_to_the_gate(app, client, post, admin, people):
    grace = people("grace@example.com", "Grace")
    signed = sign_in(app, "grace@example.com")
    path = f"/internal/gate/device/{signed['device_id']}"
    assert gate(app, client, path).status_code == 200
    before = gate(app, client, "/internal/gate/state").get_json()
    assert post(f"/admin/users/{grace.id}/active", {"active": False}).status_code == 200
    assert gate(app, client, path).status_code == 404
    after = gate(app, client, "/internal/gate/state").get_json()
    assert after["invite_secret"] != before["invite_secret"], "deactivating someone resets the invite link"
    assert after["invite_epoch"] == before["invite_epoch"] + 1


def test_listing_needs_a_connect_and_checks_host_names(app, post, admin):
    assert post("/admin/connect", {"on": True}).get_json()["connect"]["on"] is True
    refused = post("/admin/connect", {"hosts": ""})
    assert refused.status_code == 400 and "at least one Connect" in refused.get_json()["error"]
    bad = post("/admin/connect", {"hosts": "connect.example.org bad_host!"})
    assert bad.get_json() == {"error": "bad_host! is not a host name, such as connect.example.com."}
    saved = post(
        "/admin/connect", {"hosts": "https://Connect.Example.org/\nlocalhost:8443 connect.example.org"}
    )
    assert saved.get_json()["connect"]["hosts"] == ["connect.example.org", "localhost:8443"]
    many = post("/admin/connect", {"hosts": [f"c{n}.example" for n in range(6)]})
    assert many.get_json() == {"error": "List this server on at most 5 Connects."}


@pytest.mark.parametrize("value, ok", [("public", True), ("invite", True), ("everyone", False)])
def test_who_can_find_it(app, post, admin, value, ok):
    resp = post("/admin/connect", {"access": value})
    assert (resp.status_code == 200) == ok
    if ok:
        assert resp.get_json()["connect"]["access"] == value


def test_resetting_the_invite_link_changes_it(app, post, admin):
    first = post("/admin/connect", {}).get_json()["connect"]["invite_link"]
    assert first.startswith("https://connect.flaq.dev/s/") and "#k=" in first
    again = post("/admin/connect/invite/reset").get_json()["connect"]["invite_link"]
    assert again != first and again.split("#")[0] == first.split("#")[0]


def test_the_page_says_whether_the_gate_is_running(app, client, admin):
    page = client.get("/admin/connect").data.decode()
    assert "The gate is not running" in page and 'id="connect-invite"' in page
    listed = [{"host": "connect.flaq.dev", "state": "listed"}]
    status = {"connects": listed, "routes": [{"addr": "203.0.113.5:4433"}]}
    path = Path(app.config["DATA_DIR"]) / "gate-status.json"
    path.write_text(json.dumps(status))
    page = client.get("/admin/connect").data.decode()
    assert "Listed" in page and "1 way in from the internet checked: 203.0.113.5:4433" in page
    old = time.time() - 600
    os.utime(path, (old, old))
    assert "The gate is not running" in client.get("/admin/connect").data.decode()


def test_only_admins_change_the_listing(app, second_user):
    other, csrf = second_user
    assert other.post("/admin/connect", json={"on": True}, headers={"X-CSRF": csrf}).status_code in (302, 403)
    with app.app_context():
        assert db.session.query(User).count() == 2


def test_a_request_the_gate_forwards_counts_as_https_from_the_app(tmp_path):
    from flaq.gate_api import GateFor, make_token

    seen = {}
    middleware = GateFor(lambda environ, start: seen.update(environ) or [], tmp_path)
    token = make_token(tmp_path)

    def forward(**headers):
        seen.clear()
        environ = {"REMOTE_ADDR": "127.0.0.1", "wsgi.url_scheme": "http"}
        environ.update({"HTTP_" + k.upper(): v for k, v in headers.items()})
        middleware(environ, None)
        return seen["REMOTE_ADDR"], seen["wsgi.url_scheme"], seen.get("flaq.via_gate")

    assert forward(x_flaq_gate_proxy=token, x_flaq_gate_for="203.0.113.9") == ("203.0.113.9", "https", True)
    assert forward(x_flaq_gate_proxy="guess", x_flaq_gate_for="203.0.113.9") == ("127.0.0.1", "http", True)
    assert forward(x_flaq_gate_for="203.0.113.9") == ("127.0.0.1", "http", None)
    assert "HTTP_X_FLAQ_GATE_FOR" not in seen


def test_an_app_through_the_gate_never_reaches_the_gate_api(app, admin):
    from flaq.gate_api import gate_token

    with app.app_context():
        token = gate_token()
    headers = {"X-Flaq-Gate-Proxy": token, "X-Flaq-Gate": token}
    assert app.test_client().get("/internal/gate/state", headers=headers).status_code == 404


def test_the_gate_can_ask_before_the_server_is_set_up(app, client):
    state = gate(app, client, "/internal/gate/state")
    assert state.status_code == 200 and state.get_json()["on"] is False


# ———— hide my home address ————


def test_the_relay_needs_its_address_and_key_before_it_goes_on(app, client, post, admin):
    refused = post("/admin/connect/relay", {"on": True})
    assert refused.status_code == 400 and "address" in refused.get_json()["error"]
    bad = post("/admin/connect/relay", {"addr": "relay.example.com"})
    assert bad.status_code == 400 and "host and port" in bad.get_json()["error"]
    post("/admin/connect/relay", {"addr": "Relay.Example.com:7443", "key": "secret-key-1234"})
    on = post("/admin/connect/relay", {"on": True}).get_json()["relay"]
    assert on == {"on": True, "addr": "relay.example.com:7443", "key_hint": "1234"}
    state = gate(app, client, "/internal/gate/state").get_json()
    assert state["relay"] == {"addr": "relay.example.com:7443", "key": "secret-key-1234"}
    post("/admin/connect/relay", {"on": False})
    assert gate(app, client, "/internal/gate/state").get_json()["relay"] is None


def test_the_page_says_how_the_relay_is_doing(app, client, admin):
    relay = {"addr": "198.51.100.7:40000", "used": 3 * 1048576, "quota": 1024 * 1048576, "error": None}
    status = {"connects": [], "routes": [{"kind": "relay", "addr": relay["addr"]}], "relay": relay}
    (Path(app.config["DATA_DIR"]) / "gate-status.json").write_text(json.dumps(status))
    page = client.get("/admin/connect").data.decode()
    assert "Through the relay" in page and "3.0 MB of 1024 MB this month" in page
    relay.update(addr=None, error="no address for the relay")
    (Path(app.config["DATA_DIR"]) / "gate-status.json").write_text(json.dumps(status))
    assert (
        "The relay cannot be reached: no address for the relay" in client.get("/admin/connect").data.decode()
    )


# ———— names ————


def test_the_name_rules_are_the_ones_connect_has():
    """connect.py's copy of the rules against crates/flaq-proto's."""
    import re

    from flaq import connect

    rust = (Path(__file__).resolve().parents[2] / "crates/flaq-proto/src/names.rs").read_text()
    listed = re.search(r"RESERVED: &\[&str\] = &\[(.*?)\];", rust, re.S).group(1)
    assert set(re.findall(r'"([^"]+)"', listed)) == connect.RESERVED


@pytest.mark.parametrize(
    "name, ok", [("anas-place", True), ("ab", False), ("Admin", False), ("a--b", False), ("", True)]
)
def test_a_name_is_checked_and_reaches_the_gate(app, client, post, admin, name, ok):
    resp = post("/admin/connect", {"name": name, "contact": "ana@example.com"})
    assert (resp.status_code == 200) == ok
    if ok:
        state = gate(app, client, "/internal/gate/state").get_json()
        assert (state["claim"], state["contact"]) == (name.lower(), "ana@example.com")


def test_the_invite_link_uses_the_name_once_the_connect_lists_it(app, post, admin):
    post("/admin/connect", {"name": "anas-place"})
    by_id = post("/admin/connect", {}).get_json()["connect"]["invite_link"]
    assert "/s/" in by_id
    status = {"connects": [{"host": "connect.flaq.dev", "state": "listed",
                            "name": {"name": "anas-place", "ok": True, "error": ""}}], "routes": []}  # fmt: skip
    (Path(app.config["DATA_DIR"]) / "gate-status.json").write_text(json.dumps(status))
    by_name = post("/admin/connect", {}).get_json()["connect"]["invite_link"]
    assert by_name.startswith("https://connect.flaq.dev/anas-place#k=")
