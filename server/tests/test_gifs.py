"""GIF search through KLIPY: off without a key, the key tried before it is
kept, results without ads, and pictures fetched only from KLIPY."""

import pytest
import requests

from flaq import gifs

from .core_support import team

ITEM = {
    "slug": "dance-1",
    "title": "Dance",
    "type": "gif",
    "file": {
        "md": {
            "gif": {"url": "https://static.klipy.com/d/md.gif", "width": 220, "height": 160, "size": 90000}
        },
        "xs": {
            "webp": {"url": "https://static.klipy.com/d/xs.webp", "width": 90, "height": 66, "size": 9000}
        },
    },
}


class Answer:
    def __init__(self, status=200, body=None, data=b"", kind="image/gif"):
        self.status_code, self.body, self.headers = status, body, {"Content-Type": kind}
        self.raw = type("Raw", (), {"read": lambda _self, n, decode_content=True: data[:n]})()

    def json(self):
        return self.body

    def raise_for_status(self):
        if self.status_code >= 400:
            raise requests.HTTPError(str(self.status_code))


@pytest.fixture
def klipy(monkeypatch):
    asked = []

    def get(url, params=None, timeout=None, stream=False, allow_redirects=True):
        asked.append((url, params))
        if "/bad-key-0000/" in url:
            return Answer(401)
        if url.startswith("https://api.klipy.com/api/v1"):
            return Answer(body={"result": True, "data": {"data": [ITEM, {"type": "ad"}], "has_next": True}})
        return Answer(data=b"GIF89a frames")

    monkeypatch.setattr(gifs.requests, "get", get)
    return asked


def test_off_until_an_admin_saves_a_key_klipy_accepts(app, klipy):
    ada, grace = team(app)
    assert grace.ok("GET", "/api/v1/bootstrap")["features"]["gifs"] is False
    assert "off" in grace.refused("GET", "/api/v1/gifs", status=404)
    grace.refused("POST", "/admin/gifs", {"key": "good-key-1234"}, 403)
    assert "accept" in ada.refused("POST", "/admin/gifs", {"key": "bad-key-0000"}, 502)
    assert "look like" in ada.refused("POST", "/admin/gifs", {"key": "no spaces allowed"})
    assert ada.ok("POST", "/admin/gifs", {"key": "good-key-1234"})["on"]
    assert grace.ok("GET", "/api/v1/bootstrap")["features"]["gifs"] is True
    assert not ada.ok("POST", "/admin/gifs", {"key": ""})["on"]


def test_search_and_pictures_go_through_the_server(app, klipy):
    ada, grace = team(app)
    ada.ok("POST", "/admin/gifs", {"key": "good-key-1234"})
    found = grace.ok("GET", "/api/v1/gifs?q=dance&page=2")
    assert found["more"] and len(found["gifs"]) == 1  # the ad is left out
    gif = found["gifs"][0]
    assert gif["id"] == "dance-1" and gif["gif"]["width"] == 220
    assert gif["gif"]["url"].startswith("/api/v1/gifs/media?u=https%3A%2F%2Fstatic.klipy.com")
    url, params = klipy[-1]
    assert url.endswith("/good-key-1234/gifs/search") and params["q"] == "dance" and params["page"] == 2
    assert len(params["customer_id"]) == 32  # the server's, the same for everyone
    trending = grace.ok("GET", "/api/v1/gifs")
    assert trending["gifs"] and klipy[-1][0].endswith("/gifs/trending")
    resp = grace.call("GET", gif["gif"]["url"])
    assert resp.status_code == 200 and resp.data == b"GIF89a frames" and resp.mimetype == "image/gif"
    for elsewhere in (
        "https://example.com/x.gif",
        "http://static.klipy.com/x.gif",
        "https://klipy.com.evil.io/x",
    ):
        assert grace.call("GET", f"/api/v1/gifs/media?u={elsewhere}").status_code == 404


def test_what_klipy_sends_that_is_not_kept(app, monkeypatch):
    ada, _ = team(app)
    answers = iter([Answer(body={"data": {"data": []}}), Answer(500)])
    monkeypatch.setattr(gifs.requests, "get", lambda *a, **k: next(answers))
    ada.ok("POST", "/admin/gifs", {"key": "good-key-1234"})
    assert "did not answer" in ada.refused("GET", "/api/v1/gifs?q=cat", status=502)
    assert gifs.gif_json({"type": "gif", "file": {}}) is None
    assert gifs.gif_json("junk") is None
    with app.app_context():
        assert gifs.klipy_address("http://static.klipy.com/a.gif") is None
        assert gifs.klipy_address("https://klipy.com.evil.example/a.gif") is None


def test_a_picture_too_large_or_not_a_picture(app, monkeypatch):
    ada, _ = team(app)
    monkeypatch.setattr(gifs.requests, "get", lambda *a, **k: Answer(body={"data": {"data": []}}))
    ada.ok("POST", "/admin/gifs", {"key": "good-key-1234"})
    url = "/api/v1/gifs/media?u=https%3A%2F%2Fstatic.klipy.com%2Fa.gif"
    monkeypatch.setattr(gifs, "MOST_BYTES", 4)
    monkeypatch.setattr(gifs.requests, "get", lambda *a, **k: Answer(data=b"GIF89a"))
    assert "too large" in ada.refused("GET", url, status=413)
    monkeypatch.setattr(gifs, "MOST_BYTES", 1 << 20)
    monkeypatch.setattr(gifs.requests, "get", lambda *a, **k: Answer(data=b"<html>", kind="text/html"))
    assert ada.call("GET", url).mimetype == "application/octet-stream"
    monkeypatch.setattr(gifs.requests, "get", lambda *a, **k: Answer(503))
    assert "did not answer" in ada.refused("GET", url, status=502)
    asked = []  # a redirect could lead away from KLIPY: it isn't followed
    monkeypatch.setattr(gifs.requests, "get", lambda *a, **k: asked.append(k) or Answer(302))
    assert "did not answer" in ada.refused("GET", url, status=502)
    assert asked[0]["allow_redirects"] is False
