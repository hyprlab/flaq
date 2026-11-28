"""The site's three parts: the public page at /, the web app at /app, and the
admin console at /admin, and who reaches each."""

import pytest

ADMIN_PAGES = ["/admin", "/admin/people", "/admin/settings", "/admin/security"]


def test_the_public_page_needs_no_account(app, admin):
    html = app.test_client().get("/").data.decode()
    assert "Private messaging on your own server, end-to-end encrypted." in html
    assert 'href="/login">Sign in</a>' in html and "Open Flaq" not in html


def test_the_public_page_offers_sign_up_only_while_it_is_open(app, post, admin):
    assert 'href="/register">Create an account</a>' in app.test_client().get("/").data.decode()
    post("/admin/registration", {"open": False})
    assert "Create an account" not in app.test_client().get("/").data.decode()


def test_the_public_page_for_someone_signed_in(client, admin, second_user):
    html = client.get("/").data.decode()
    assert 'href="/app">Open Flaq</a>' in html and 'href="/admin">Server admin</a>' in html
    other, _ = second_user
    html = other.get("/").data.decode()
    assert "Open Flaq" in html and "Server admin" not in html


@pytest.mark.parametrize("path", ADMIN_PAGES)
def test_every_admin_page_renders_for_an_admin(client, admin, path):
    resp = client.get(path)
    assert resp.status_code == 200 and resp.mimetype == "text/html"
    html = resp.data.decode()
    assert f'class="navitem is-active" href="{path}" aria-current="page"' in html
    assert 'class="btn btn--ghost admin-back" href="/app">' in html and "Back to Flaq" in html


@pytest.mark.parametrize("path", ADMIN_PAGES)
def test_admin_pages_are_refused_to_everyone_else(app, admin, second_user, path):
    other, _ = second_user
    assert other.get(path).status_code == 403
    resp = app.test_client().get(path)
    assert resp.status_code == 302 and resp.headers["Location"] == f"/login?next={path}"


def test_the_overview_says_how_the_server_runs(client, admin):
    html = client.get("/admin").data.decode()
    assert "<dt>Database</dt><dd>SQLite</dd>" in html
    assert "<dt>Live updates</dt><dd>Within one process</dd>" in html
    assert "<dt>Turnstile</dt><dd>Off</dd>" in html


def test_settings_lead_admins_to_the_console(client, admin, second_user):
    html = client.get("/app").data.decode()
    assert '<a class="navitem settings-navlink" href="/admin">' in html
    assert 'aria-label="Server admin"' not in html
    other, _ = second_user
    assert "settings-navlink" not in other.get("/app").data.decode()


def test_chat_settings_keep_only_personal_sections(client, admin):
    html = client.get("/app").data.decode()
    assert 'data-pane="emoji"' in html
    assert 'data-pane="admin"' not in html and 'data-pane="security"' not in html
