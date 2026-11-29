"""Email from the server (mail.py) and a forgotten password set again by
emailed link (forgot.py). No mail leaves: the SMTP connection is a fake
that keeps what it was given."""

import smtplib

import pytest

from flaq import mail
from flaq.models import ApiToken, User, db

from .conftest import auth_for
from .test_admin import setting, signs_in

REAL_LATER = mail.later
SMTP = {"host": "smtp.example.com", "port": "2525", "security": "none", "username": "me", "password": "pw"}
SENDER = "Flaq <no-reply@chat.example>"


class FakeSmtp:
    sent: list = []
    refuse: Exception | None = None

    def __init__(self, host, port, timeout=None, context=None):
        self.host, self.port, self.tls = host, port, context is not None
        self.login_as = None

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False

    def starttls(self, context=None):
        self.tls = True

    def login(self, username, password):
        self.login_as = (username, password)

    def send_message(self, message):
        if FakeSmtp.refuse:
            raise FakeSmtp.refuse
        FakeSmtp.sent.append((self, message))


@pytest.fixture()
def outbox(monkeypatch):
    """What was sent, as (connection, message), with mail sent at once."""
    FakeSmtp.sent, FakeSmtp.refuse = [], None
    monkeypatch.setattr(smtplib, "SMTP", FakeSmtp)
    monkeypatch.setattr(smtplib, "SMTP_SSL", FakeSmtp)
    monkeypatch.setattr(mail, "later", lambda *args: mail._deliver(*args))
    return FakeSmtp.sent


@pytest.fixture()
def mailing(post, admin, outbox):
    resp = post("/admin/mail", SMTP | {"from": SENDER})
    assert resp.status_code == 200, resp.get_json()
    return outbox


def forgot(client, email="other@example.com"):
    return client.post("/api/v1/auth/forgot", json={"email": email})


def link_in(message) -> str:
    body = message.get_content()
    return next(word for word in body.split() if "/account/reset/" in word)


def test_the_mail_settings_keep_their_password_and_say_where_links_go(app, post, mailing):
    assert setting(app, "smtp_password") == "pw"
    resp = post("/admin/mail", SMTP | {"from": SENDER, "password": ""})
    shown = resp.get_json()["mail"]
    assert shown["has_password"] and "password" not in shown and shown["links"] == "http://localhost"
    assert setting(app, "smtp_password") == "pw"


@pytest.mark.parametrize(
    "body, error",
    [
        ({"port": "x"}, "The port is a number, such as 587."),
        ({"port": "70000"}, "The port is a number, such as 587."),
        ({"security": "ssl"}, "Choose how to reach the mail server."),
        ({"from": "nobody"}, "The sender is not an email address."),
    ],
)
def test_the_mail_settings_refuse_what_is_not_one(post, admin, body, error):
    resp = post("/admin/mail", SMTP | body)
    assert resp.status_code == 400 and resp.get_json() == {"error": error}


def test_a_test_message_goes_to_the_admin_and_says_what_failed(post, mailing):
    assert post("/admin/mail/test").status_code == 200
    conn, message = mailing[-1]
    assert message["To"] == "admin@example.com" and message["From"] == SENDER
    assert conn.login_as == ("me", "pw") and not conn.tls
    FakeSmtp.refuse = smtplib.SMTPRecipientsRefused({"admin@example.com": (550, b"No such user")})
    resp = post("/admin/mail/test")
    assert resp.status_code == 502 and resp.get_json()["error"].startswith("The mail server said:")


def test_the_mail_server_is_reached_the_way_the_admin_chose(post, mailing):
    post("/admin/mail", SMTP | {"from": SENDER, "security": "starttls", "username": ""})
    post("/admin/mail/test")
    conn = mailing[-1][0]
    assert conn.tls and conn.login_as is None and conn.port == 2525


def test_no_test_message_without_a_mail_server(post, admin):
    resp = post("/admin/mail/test")
    assert resp.status_code == 400 and resp.get_json() == {"error": "Set a mail server and a sender first."}


def test_the_apps_learn_whether_a_forgotten_password_can_be_emailed(client, post, admin):
    assert client.get("/.well-known/flaq").get_json()["email_resets"] is False
    assert forgot(client).status_code == 409
    post("/admin/mail", SMTP | {"from": SENDER})
    assert client.get("/api/v1/server").get_json()["server"]["email_resets"] is True


def test_a_forgotten_password_is_emailed_only_to_an_account_here(app, client, mailing, people):
    people("other@example.com", "Grace")
    for email in ("other@example.com", "nobody@example.com"):
        resp = forgot(client, email)
        assert resp.status_code == 200 and resp.get_json() == {"ok": True}
    assert [m["To"] for _c, m in mailing] == ["other@example.com"]
    assert "/account/reset/" in link_in(mailing[0][1])


def test_the_link_sets_a_new_password_once_and_starts_a_new_identity(app, client, mailing, people):
    people("other@example.com", "Grace")
    forgot(client)
    path = link_in(mailing[0][1]).removeprefix("http://localhost")
    page = client.get(path)
    assert page.status_code == 200 and b"other@example.com" in page.data and b"/js/reset.js" in page.data
    csrf = page.data.split(b'name="csrf" content="')[1].split(b'"')[0].decode()
    auth = auth_for(app, "other@example.com", "new password")
    resp = client.post(path, json={"auth": auth}, headers={"X-CSRF": csrf})
    assert resp.status_code == 200
    with app.app_context():
        user = User.query.filter_by(username="other@example.com").one()
        assert user.public_key is None and ApiToken.query.filter_by(user_id=user.id).count() == 0
    assert signs_in(app, "other@example.com", "new password")
    assert not signs_in(app, "other@example.com", "password1")
    assert client.get(path).status_code == 410
    again = client.post(path, json={"auth": auth}, headers={"X-CSRF": csrf})
    assert again.status_code == 410


def test_no_link_for_an_account_from_another_home_or_a_deactivated_one(app, client, post, mailing, people):
    people("other@example.com", "Grace")
    post("/admin/users", {"handle": "@ana@elsewhere.example"})
    with app.app_context():
        user = User.query.filter_by(username="other@example.com").one()
        user.is_active = False
        db.session.commit()
        remote = User.query.filter_by(home="elsewhere.example").one().username
    forgot(client)
    forgot(client, remote)
    assert mailing == []
    assert client.get("/account/reset/not-a-link").status_code == 410


def test_asking_for_links_is_throttled(app, client, mailing):
    codes = [forgot(client, f"x{i}@example.com").status_code for i in range(9)]
    assert codes[-1] == 429 and set(codes[:-1]) == {200}


def test_mail_that_cannot_go_out_is_logged_not_raised(app, mailing, caplog):
    FakeSmtp.refuse = OSError("connection refused")
    with app.app_context():
        server = mail.smtp()
    REAL_LATER(server, "a@example.com", "s", "b").join()
    assert "could not send mail: connection refused" in caplog.text
