"""What the template guarantees.

These cover what is easy to break while reshaping the app and expensive to
notice later: the setup gate, CSRF, who may change a message, the admin
guard, and the error shapes the client depends on. Add to them rather than
replacing them.
"""


def test_fresh_install_steers_to_setup(client):
    resp = client.get("/")
    assert resp.status_code == 302
    assert resp.headers["Location"].endswith("/setup")


def test_health_answers_before_setup(client):
    resp = client.get("/healthz")
    assert resp.status_code == 200
    assert resp.get_json()["ok"] is True


def test_setup_runs_once(client, csrf, admin):
    assert client.get("/").status_code == 200
    again = client.post(
        "/setup", json={"username": "x@example.com", "password": "password1"}, headers={"X-CSRF": csrf}
    )
    assert again.status_code == 409


def test_post_without_csrf_is_refused(client, csrf, admin):
    resp = client.post("/api/v1/conversations/1/messages", json={"text": "x"})
    assert resp.status_code == 400
    assert "error" in resp.get_json()


def general(client) -> int:
    convs = client.get("/api/v1/conversations").get_json()["conversations"]
    return next(c["id"] for c in convs if c["name"] == "general")


def test_setup_makes_general_and_random(client, admin):
    names = {
        c["name"]: c["is_default"] for c in client.get("/api/v1/conversations").get_json()["conversations"]
    }
    assert names == {"general": True, "random": True}


def test_message_round_trip(client, csrf, admin):
    h = {"X-CSRF": csrf}
    conv = general(client)
    sent = client.post(f"/api/v1/conversations/{conv}/messages", json={"text": "Write it down"}, headers=h)
    message = sent.get_json()["message"]
    assert client.get(f"/api/v1/messages/{message['id']}").get_json()["message"]["text"] == "Write it down"
    edited = client.patch(f"/api/v1/messages/{message['id']}", json={"text": "Changed"}, headers=h)
    assert edited.get_json()["message"]["text"] == "Changed"
    assert client.delete(f"/api/v1/messages/{message['id']}", headers=h).status_code == 200
    assert client.get(f"/api/v1/messages/{message['id']}").get_json()["message"]["deleted"] is True


def test_a_message_needs_text(client, csrf, admin):
    resp = client.post(
        f"/api/v1/conversations/{general(client)}/messages", json={"text": "  "}, headers={"X-CSRF": csrf}
    )
    assert resp.status_code == 400 and resp.get_json()["error"]


def test_messages_belong_to_their_author(client, csrf, admin, second_user):
    conv = general(client)
    mine = client.post(
        f"/api/v1/conversations/{conv}/messages", json={"text": "Mine"}, headers={"X-CSRF": csrf}
    )
    msg_id = mine.get_json()["message"]["id"]
    other, token = second_user
    h = {"X-CSRF": token}
    assert other.patch(f"/api/v1/messages/{msg_id}", json={"text": "Stolen"}, headers=h).status_code in (
        403,
        404,
    )
    assert other.delete(f"/api/v1/messages/{msg_id}", headers=h).status_code in (403, 404)
    assert client.get(f"/api/v1/messages/{msg_id}").get_json()["message"]["text"] == "Mine"


def test_admin_routes_refuse_a_plain_account(second_user):
    other, token = second_user
    assert (
        other.post("/admin/registration", json={"open": False}, headers={"X-CSRF": token}).status_code == 403
    )


def test_admin_cannot_deactivate_or_demote_itself(client, csrf, admin):
    h = {"X-CSRF": csrf}
    assert (
        client.post(
            "/admin/users", json={"username": "b@example.com", "password": "password1"}, headers=h
        ).status_code
        == 200
    )
    assert client.post("/admin/users/1/active", json={"active": False}, headers=h).status_code == 400
    assert client.post("/admin/users/1/toggle-admin", headers=h).status_code == 400


def test_instance_settings_are_range_checked(client, csrf, admin):
    h = {"X-CSRF": csrf}
    assert client.post("/admin/instance", json={"worker_minutes": 99999}, headers=h).status_code == 400
    assert client.post("/admin/instance", json={"worker_minutes": "x"}, headers=h).status_code == 400
    assert client.post("/admin/instance", json={"worker_minutes": 30}, headers=h).status_code == 200


def test_registration_can_be_closed(client, csrf, admin, app):
    client.post("/admin/registration", json={"open": False}, headers={"X-CSRF": csrf})
    stranger = app.test_client()
    resp = stranger.get("/register")
    assert resp.status_code == 302 and resp.headers["Location"].endswith("/login")


def test_login_next_cannot_leave_the_site(client, csrf, admin):
    client.post("/logout", headers={"X-CSRF": csrf})
    for bad in ("https://example.net/", "//example.net/", "/\\example.net"):
        resp = client.post(
            f"/login?next={bad}",
            data={
                "_csrf": csrf,
                "username": admin["username"],
                "password": admin["password"],
            },
        )
        assert resp.headers["Location"] in ("/", "http://localhost/"), bad
        client.post("/logout", headers={"X-CSRF": csrf})


def test_failed_sign_ins_are_throttled(client, csrf, admin):
    client.post("/logout", headers={"X-CSRF": csrf})
    data = {"_csrf": csrf, "username": admin["username"], "password": "wrong-password"}
    codes = [client.post("/login", data=data).status_code for _ in range(9)]
    assert codes[:8] == [401] * 8 and codes[8] == 429


def test_errors_are_json_for_the_api_and_a_page_for_people(client, csrf, admin):
    api = client.get("/api/v1/messages/999", headers={"X-CSRF": csrf})
    assert api.status_code == 404 and "error" in api.get_json()
    page = client.get("/no-such-page")
    assert page.status_code == 404 and b"error-code" in page.data


def test_signed_out_api_calls_get_json_401(app, admin):
    stranger = app.test_client()
    resp = stranger.get("/api/v1/me", headers={"Accept": "application/json"})
    assert resp.status_code == 401 and "error" in resp.get_json()


def test_security_headers(client):
    resp = client.get("/login", follow_redirects=True)
    assert resp.headers["X-Frame-Options"] == "DENY"
    assert resp.headers["X-Content-Type-Options"] == "nosniff"
    assert resp.headers["Cache-Control"] == "no-store"


def test_changelog_renders_in_the_about_tab(client, csrf, admin):
    from tack import __version__

    body = client.get("/").data.decode()
    assert "Changelog" in body and __version__ in body


def test_admin_tab_shows_instance_counts(client, csrf, admin):
    """A dict key named like a dict method ("items") renders as the method in
    Jinja; the stats must come out as numbers."""
    client.post(
        f"/api/v1/conversations/{general(client)}/messages", json={"text": "One"}, headers={"X-CSRF": csrf}
    )
    body = client.get("/").data.decode()
    assert '<dd data-stat="people">1</dd>' in body and '<dd data-stat="messages">1</dd>' in body
    assert "built-in method" not in body


def test_a_client_that_accepts_anything_is_sent_to_sign_in(app, admin):
    resp = app.test_client().get("/", headers={"Accept": "*/*"})
    assert resp.status_code == 302 and "/login" in resp.headers["Location"]
