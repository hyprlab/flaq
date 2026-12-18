"""Fetching from addresses someone outside the server chose: public ones
only, checked again on the connection itself, and no redirects."""

import socket
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer

import pytest
import requests

from flaq import joining, outbound
from flaq.models import set_setting


@pytest.mark.parametrize("address", ["127.0.0.1", "10.0.0.7", "169.254.169.254", "::1", "::ffff:192.168.1.2"])
def test_addresses_that_are_not_public(address):
    assert outbound.is_private(address)


def test_public_addresses():
    assert not outbound.is_private("93.184.216.34") and not outbound.is_private("2606:4700::1111")


@pytest.mark.parametrize("url", ["http://127.0.0.1:6379/", "https://localhost/.well-known/flaq"])
def test_a_private_address_is_never_asked(url):
    with pytest.raises(outbound.PrivateAddress):
        outbound.get(url, timeout=2)


def test_a_name_that_resolves_again_to_a_private_address_is_caught_on_the_connection(monkeypatch):
    listener = socket.create_server(("127.0.0.1", 0))
    port, real, calls = listener.getsockname()[1], socket.getaddrinfo, []

    def rebinding(host, *args, **kwargs):
        calls.append(host)
        if len(calls) == 1:  # the check sees a public address, the connection a private one
            return [(socket.AF_INET, socket.SOCK_STREAM, 6, "", ("93.184.216.34", port))]
        return real("127.0.0.1", *args, **kwargs)

    monkeypatch.setattr(socket, "getaddrinfo", rebinding)
    try:
        with pytest.raises(outbound.PrivateAddress):
            outbound.get(f"http://rebound.example:{port}/", timeout=2)
    finally:
        listener.close()


def test_redirects_are_not_followed(monkeypatch):
    seen = []
    monkeypatch.setattr(outbound.requests, "get", lambda url, **kw: seen.append(kw))
    monkeypatch.setattr(outbound._public, "get", lambda url, **kw: seen.append(kw))
    outbound.get("https://a.example/", timeout=2)
    outbound.get("https://a.example/", timeout=2, private_ok=True)
    assert [kw["allow_redirects"] for kw in seen] == [False, False]


def test_a_home_the_admin_named_may_be_on_their_own_network(app, monkeypatch):
    asked = []

    def get(url, timeout, private_ok):
        asked.append(private_ok)
        raise outbound.PrivateAddress(url)

    monkeypatch.setattr(joining.outbound, "get", get)
    with app.test_request_context():
        set_setting("accept_homes", "any")
        set_setting("accept_list", "lan.example")
        for domain in ("lan.example", "redis:6379"):
            with pytest.raises(Exception, match="could not be reached"):
                joining.fetch_key(domain)
    assert asked == [True, False]


class _Hello(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"hello")

    def log_message(self, *args):
        pass


def test_a_public_address_is_fetched(monkeypatch):
    server = HTTPServer(("127.0.0.1", 0), _Hello)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    monkeypatch.setattr(outbound, "is_private", lambda address: False)  # stands in for a public one
    try:
        assert outbound.get(f"http://127.0.0.1:{server.server_port}/", timeout=2).text == "hello"
    finally:
        server.shutdown()
        server.server_close()


def test_a_name_that_does_not_resolve_fails_as_any_unreachable_one(monkeypatch):
    def nowhere(*args, **kwargs):
        raise socket.gaierror("Name or service not known")

    monkeypatch.setattr(socket, "getaddrinfo", nowhere)
    with pytest.raises(requests.ConnectionError):
        outbound.get("https://nowhere.example/", timeout=2)
