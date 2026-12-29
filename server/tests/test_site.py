"""The browser's pages: the public page at /, which says how to join from
the app, and the admin console at /admin, and who reaches each."""

import pytest

ADMIN_PAGES = ["/admin", "/admin/people", "/admin/settings", "/admin/security"]


def test_the_public_page_needs_no_account(app, admin):
    html = app.test_client().get("/").data.decode()
    assert '<h1 class="wordmark">Flaq</h1>' in html
    assert '<code class="site-address">http://localhost</code>' in html
    assert "You can create your account in the app." in html
    assert 'href="https://github.com/hyprlab/flaq/releases?q=desktop"' in html
    assert 'href="/admin">Admin console</a>' in html


def test_the_public_page_says_when_no_one_new_is_taken(app, post, admin):
    post("/admin/registration", {"open": False})
    html = app.test_client().get("/").data.decode()
    assert "This server is not taking new accounts. Ask its admin for an invite link." in html


def test_the_public_page_shows_the_servers_own_name(app, post, admin):
    post("/admin/server/name", {"name": "The Lovelace house"})
    html = app.test_client().get("/").data.decode()
    assert "<title>The Lovelace house</title>" in html and ">The Lovelace house</h1>" in html


@pytest.mark.parametrize("path", ADMIN_PAGES)
def test_every_admin_page_renders_for_an_admin(client, admin, path):
    resp = client.get(path)
    assert resp.status_code == 200 and resp.mimetype == "text/html"
    html = resp.data.decode()
    assert f'class="navitem is-active" href="{path}" aria-current="page"' in html
    assert '<form method="post" action="/admin/logout" class="popover-actions">' in html
    assert 'popovertarget="sign-out-ask"' in html and "/static/ui/js/popover.js" in html


@pytest.mark.parametrize("path", ADMIN_PAGES)
def test_admin_pages_are_refused_to_everyone_else(app, admin, second_user, path):
    other, _ = second_user
    assert other.get(path).status_code == 403
    resp = app.test_client().get(path)
    assert resp.status_code == 302 and resp.headers["Location"] == f"/admin/login?next={path}"


def test_the_overview_says_how_the_server_runs(client, admin):
    html = client.get("/admin").data.decode()
    assert "<dt>Database</dt><dd>SQLite</dd>" in html
    assert "<dt>Live updates</dt><dd>Within one process</dd>" in html
    assert "<dt>Turnstile</dt><dd>Off</dd>" in html
    assert "<dt>Address for the apps</dt><dd><code>http://localhost</code></dd>" in html
    assert "<dt>Server id</dt>" in html


def test_the_address_is_the_public_url_when_one_is_set(app, admin):
    app.config["PUBLIC_URL"] = "https://chat.example.com"
    html = app.test_client().get("/", base_url="https://chat.example.com").data.decode()
    assert '<code class="site-address">https://chat.example.com</code>' in html


def test_a_message_link_opens_the_app_and_tells_nothing(app, admin):
    html = app.test_client().get("/c/7/1234").data.decode()
    assert "This link opens a message on Flaq in the Flaq app" in html
    assert "flaq://" not in html
    app.config["PUBLIC_URL"] = "https://chat.example"
    page = app.test_client().get("/c/7/1234", base_url="https://chat.example")
    assert 'href="flaq://chat.example/c/7/1234">Open in Flaq</a>' in page.data.decode()
    missing = app.test_client().get("/c/999/999", base_url="https://chat.example")
    assert missing.status_code == 200 and 'href="flaq://chat.example/c/999/999">' in missing.data.decode()


def test_the_card_pages_are_flaqs_own_without_the_ui_kit(app, admin):
    """A kit sync can't change the sign-in or the pages about the server."""
    client = app.test_client()
    for path in ("/", "/c/1/2", "/admin/login"):
        html = client.get(path).get_data(as_text=True)
        assert "/css/card.css" in html and "/ui/css/" not in html, path
