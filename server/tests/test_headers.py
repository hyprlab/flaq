"""The headers every response carries, what may be cached, and the health
check that answers before anything else."""

import pytest

SECURITY_HEADERS = {
    "X-Content-Type-Options": "nosniff",
    "X-Frame-Options": "DENY",
    "Referrer-Policy": "same-origin",
    # security.py lets this site itself ask for the microphone.
    "Permissions-Policy": "camera=(), microphone=(self), geolocation=()",
}


@pytest.mark.parametrize("url", ["/setup", "/healthz", "/static/img/icon-64.png"])
def test_every_response_carries_the_security_headers(client, url):
    resp = client.get(url)
    for name, value in SECURITY_HEADERS.items():
        assert resp.headers[name] == value


def test_only_html_is_no_store(client, csrf, admin):
    assert client.get("/app").headers["Cache-Control"] == "no-store"
    assert client.get("/app/c/1").headers["Cache-Control"] == "no-store"
    assert "no-store" not in client.get("/healthz").headers.get("Cache-Control", "")
    assert "no-store" not in client.get("/api/v1/me").headers.get("Cache-Control", "")
    assert "no-store" not in client.get("/static/img/icon-64.png").headers.get("Cache-Control", "")


def test_health_reports_the_version(client):
    from flaq import __version__

    assert client.get("/healthz").get_json() == {"ok": True, "version": __version__}


def test_health_fails_when_the_database_does(client, monkeypatch):
    from flaq.models import db

    def broken(*a, **k):
        raise RuntimeError("database gone")

    monkeypatch.setattr(db.session, "execute", broken)
    resp = client.get("/healthz")
    assert resp.status_code == 503 and resp.get_json() == {"ok": False}
