"""PUBLIC_URL: plain-HTTP visits go to the server's HTTPS address, since the
app can't encrypt on an insecure page, without ever looping."""

import pytest

PUBLIC = "https://chat.example.com"


@pytest.fixture()
def public(app):
    app.config["PUBLIC_URL"] = PUBLIC
    return app


def test_a_plain_http_visit_goes_to_the_https_address(public):
    resp = public.test_client().get("/app/c/3?x=1", base_url="http://10.7.1.4:8106")
    assert resp.status_code == 307
    assert resp.headers["Location"] == PUBLIC + "/app/c/3?x=1"


def test_a_form_post_keeps_its_method_on_the_way(public):
    resp = public.test_client().post("/login", base_url="http://10.7.1.4:8106")
    assert resp.status_code == 307 and resp.headers["Location"] == PUBLIC + "/login"


def test_an_https_visit_stays(public):
    resp = public.test_client().get("/healthz", base_url=PUBLIC)
    assert resp.status_code == 200
    assert public.test_client().get("/login", base_url=PUBLIC).status_code != 307


def test_the_health_check_stays_on_plain_http(public):
    assert public.test_client().get("/healthz", base_url="http://127.0.0.1:8000").status_code == 200


def test_the_public_host_over_http_without_a_trusted_proxy_stays(public):
    """A proxy that doesn't say it was HTTPS looks like plain HTTP: redirecting
    that would loop forever."""
    resp = public.test_client().get("/login", base_url="http://chat.example.com")
    assert resp.status_code != 307


def test_the_public_host_over_http_through_a_trusted_proxy_goes(public):
    public.config["TRUST_PROXY"] = 1
    resp = public.test_client().get("/login", base_url="http://chat.example.com")
    assert resp.status_code == 307 and resp.headers["Location"] == PUBLIC + "/login"


@pytest.mark.parametrize("url", ["", "http://chat.example.com"])
def test_without_an_https_public_url_nothing_moves(app, url):
    app.config["PUBLIC_URL"] = url
    assert app.test_client().get("/login", base_url="http://10.7.1.4:8106").status_code != 307
