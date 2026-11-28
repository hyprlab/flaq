"""The sign-in throttle (the admin console's here; the apps' share it, in
test_core_tokens.py), and the proxy setting it depends on."""

import time

import pytest

import flaq

from .conftest import auth_for, token_for
from .test_auth import login

THROTTLED = "Too many attempts. Wait a few minutes and try again."


@pytest.fixture()
def stranger(app, admin):
    client = app.test_client()
    return client, token_for(client)


def test_eight_failures_lock_the_pair_even_with_the_right_password(stranger):
    client, token = stranger
    for _ in range(8):
        assert login(client, token, password="nope-nope").status_code == 401
    resp = login(client, token)
    assert resp.status_code == 429 and resp.get_json()["error"] == THROTTLED


def test_the_lock_is_per_account(app, stranger, post):
    post(
        "/admin/users",
        {"username": "b@example.com", "auth": auth_for(app, "b@example.com"), "is_admin": True},
    )
    client, token = stranger
    for _ in range(8):
        login(client, token, password="nope-nope")
    assert login(client, token, username="b@example.com").status_code == 200


def test_a_success_clears_the_count(stranger):
    client, token = stranger
    for _ in range(7):
        login(client, token, password="nope-nope")
    assert login(client, token).status_code == 200
    client.post("/admin/logout", data={"_csrf": token})
    codes = [login(client, token, password="nope-nope").status_code for _ in range(9)]
    assert codes == [401] * 8 + [429]


def test_the_lock_lifts_after_fifteen_minutes(stranger, monkeypatch):
    client, token = stranger
    for _ in range(8):
        login(client, token, password="nope-nope")
    later = time.monotonic() + 15 * 60 + 1
    monkeypatch.setattr(time, "monotonic", lambda: later)
    assert login(client, token).status_code == 200


def forwarded(client, token, address, password):
    body = {
        "username": "admin@example.com",
        "auth": auth_for(client.application, "admin@example.com", password),
    }
    return client.post("/admin/login", json=body, headers={"X-CSRF": token, "X-Forwarded-For": address})


def test_without_trust_proxy_forwarded_addresses_are_ignored(stranger):
    client, token = stranger
    for n in range(8):
        forwarded(client, token, f"10.0.0.{n}", "nope-nope")
    assert login(client, token).status_code == 429


def test_with_trust_proxy_each_forwarded_address_counts_alone(app, admin):
    class Proxied(flaq.config.Config):
        TESTING = True
        TRUST_PROXY = 1

    proxied = flaq.create_app(Proxied)
    client = proxied.test_client()
    token = token_for(client)
    for _ in range(8):
        forwarded(client, token, "10.0.0.1", "nope-nope")
    assert forwarded(client, token, "10.0.0.2", "password1").status_code == 200
