"""Invite links (invites.py): made, listed and revoked on the People page;
the page a link opens and the app's lookup; and the accounts they let in,
signed up here or joining with a passport, while sign-up is closed."""

from datetime import timedelta

import pytest

from flaq import invites
from flaq.auth import Throttle
from flaq.models import Invite, User, db, utcnow
from flaq.validation import Refused

from . import home_people
from .test_signup import register

# The fixtures of accounts from another home (home_people.py).
people, visitor = home_people.people, home_people.visitor

CLOSED = "This server is not taking new accounts. Ask its admin for an invite link."
REASONS = {
    "expired": ("This invite link has expired.", 410),
    "used_up": ("This invite link has been used up.", 410),
    "revoked": ("This invite link was revoked.", 410),
    "unknown": ("This invite link isn't valid.", 404),
}


def make(post, **fields) -> dict:
    resp = post("/admin/invites", fields)
    assert resp.status_code == 201, resp.get_json()
    return resp.get_json()["invite"]


def change(app, invite: dict, **columns) -> None:
    with app.app_context():
        row = db.session.get(Invite, invite["id"])
        for name, value in columns.items():
            setattr(row, name, value)
        db.session.commit()


def uses(app, invite: dict) -> int:
    with app.app_context():
        return db.session.get(Invite, invite["id"]).uses


def spoiled(app, post, state: str) -> str:
    """The code of a link in this state."""
    if state == "unknown":
        return "no-such-code-at-all-here"
    made = make(post, max_uses=1)
    past = utcnow() - timedelta(minutes=1)
    spoil = {"expired": {"expires_at": past}, "used_up": {"uses": 1}, "revoked": {"revoked_at": past}}
    change(app, made, **spoil[state])
    return made["code"]


# ———— the People page ————


def test_admins_make_invite_links(app, post, admin):
    made = make(post)
    assert len(made["code"]) == 22 and made["link"] == f"http://localhost/invite/{made['code']}"
    assert (made["label"], made["max_uses"], made["uses"], made["state"]) == ("", None, 0, "usable")
    assert made["created_by_name"] == "Ada"
    with app.app_context():
        row = db.session.get(Invite, made["id"])
        assert timedelta(days=6, hours=23) < row.expires_at - utcnow() <= timedelta(days=7)
    forever = make(post, label="  Book club " + "x" * 80, days=None, max_uses="3")
    assert forever["expires_at"] is None and forever["max_uses"] == 3 and len(forever["label"]) == 60
    assert make(post, days=1)["expires_at"] < make(post, days=30)["expires_at"]


@pytest.mark.parametrize(
    "body, error",
    [
        ({"days": 3}, "Choose when the link stops working."),
        ({"days": True}, "Choose when the link stops working."),
        ({"days": "7"}, "Choose when the link stops working."),
        ({"max_uses": 0}, "The number of uses must be between 1 and 10000."),
        ({"max_uses": "lots"}, "The number of uses must be a number."),
    ],
)
def test_what_an_invite_cant_be(post, admin, body, error):
    resp = post("/admin/invites", body)
    assert resp.status_code == 400 and resp.get_json() == {"error": error}


def test_the_list_holds_the_links_not_revoked_and_revoking_can_be_undone(app, client, post, admin):
    first, second = make(post, label="first"), make(post, label="second")
    change(app, first, uses=0, max_uses=0)
    listed = client.get("/admin/invites").get_json()["invites"]
    assert [i["label"] for i in listed] == ["second", "first"] and listed[1]["state"] == "used_up"
    revoked = post(f"/admin/invites/{second['id']}/revoke").get_json()["invite"]
    assert revoked["state"] == "revoked"
    assert [i["label"] for i in client.get("/admin/invites").get_json()["invites"]] == ["first"]
    back = post(f"/admin/invites/{second['id']}/revoke", {"revoked": False}).get_json()["invite"]
    assert back["state"] == "usable"
    assert post("/admin/invites/999/revoke").status_code == 404


def test_the_link_is_at_the_public_address(app, post, admin):
    app.config["PUBLIC_URL"] = "http://chat.example"
    made = make(post)
    assert made["link"] == f"http://chat.example/invite/{made['code']}"


def test_only_admins_manage_invite_links(app, post, admin, second_user):
    made = make(post)
    member, csrf = second_user
    assert member.get("/admin/invites").status_code == 403
    assert member.post("/admin/invites", json={}).status_code == 403
    assert member.post(f"/admin/invites/{made['id']}/revoke", json={}).status_code == 403
    nobody = app.test_client()
    assert nobody.get("/admin/invites", headers={"X-CSRF": "x"}).status_code == 401


def test_the_people_page_has_the_invite_links(client, admin):
    html = client.get("/admin/people").data.decode()
    assert 'id="invite-new"' in html and 'id="invite-list"' in html


# ———— the link, for anyone ————


def test_a_usable_link_opens_a_page_that_says_how_to_join(app, post, admin):
    post("/admin/server/name", {"name": "<b>Ana's</b>"})
    post("/admin/registration", {"open": False})
    made = make(post)
    resp = app.test_client().get(f"/invite/{made['code']}")
    html = resp.data.decode()
    assert resp.status_code == 200
    assert "You're invited to join &lt;b&gt;Ana&#39;s&lt;/b&gt; on Flaq." in html and "<b>Ana" not in html
    assert 'href="https://flaq.dev/#install"' in html
    assert f'<code class="site-address" data-invite-link>{made["link"]}</code>' in html
    assert "<b>I have an invite link</b>" in html and "This link works until" in html
    assert "invite.js" in html


def test_the_page_opens_the_app_on_the_link_over_https(app, post, admin):
    made = make(post)
    assert "flaq://" not in app.test_client().get(f"/invite/{made['code']}").data.decode()
    app.config["PUBLIC_URL"] = "https://chat.example"
    page = app.test_client().get(f"/invite/{made['code']}", base_url="https://chat.example")
    html = page.data.decode()
    assert f'href="flaq://chat.example/invite/{made["code"]}">Open in Flaq</a>' in html


def test_the_apps_look_a_usable_link_up(app, post, admin):
    made = make(post, days=None)
    resp = app.test_client().get(f"/api/v1/invites/{made['code']}")
    assert resp.status_code == 200 and resp.get_json() == {"name": "Flaq", "expires_at": None}
    timed = make(post)
    assert (
        app.test_client().get(f"/api/v1/invites/{timed['code']}").get_json()["expires_at"]
        == timed["expires_at"]
    )


@pytest.mark.parametrize("state", REASONS)
def test_a_link_that_lets_no_one_in_says_why(app, post, admin, state):
    code, (reason, status) = spoiled(app, post, state), REASONS[state]
    page = app.test_client().get(f"/invite/{code}")
    assert page.status_code == status and page.mimetype == "text/html"
    html = page.data.decode().replace("&#39;", "'")
    assert f"{reason} Ask whoever sent it for a new one." in html and "data-invite-link" not in html
    looked = app.test_client().get(f"/api/v1/invites/{code}")
    assert looked.status_code == status and looked.get_json() == {"error": reason}


def test_guessing_codes_is_slowed_down(app, admin):
    app.extensions["sign_in_throttle"] = Throttle(3, 900)
    client = app.test_client()
    for n in range(3):
        assert client.get(f"/api/v1/invites/guess{n}").status_code == 404
    assert client.get("/api/v1/invites/guess9").status_code == 429
    page = client.get("/invite/guess9")
    assert page.status_code == 429 and "Too many attempts" in page.data.decode()


# ———— signing up with one ————


def test_an_invite_lets_someone_in_while_sign_up_is_closed(app, post, admin):
    post("/admin/registration", {"open": False})
    made = make(post)
    refused = register(app.test_client())
    assert refused.status_code == 403 and refused.get_json() == {"error": CLOSED}
    joined = register(app.test_client(), invite=made["code"])
    assert joined.status_code == 201 and joined.get_json()["user"]["email"] == "new@example.com"
    assert uses(app, made) == 1
    by_link = register(app.test_client(), email="b@example.com", invite=made["link"] + "/")
    assert by_link.status_code == 201 and uses(app, made) == 2


@pytest.mark.parametrize("state", REASONS)
def test_a_bad_invite_is_refused_with_its_reason(app, post, admin, state):
    post("/admin/registration", {"open": False})
    code, (reason, status) = spoiled(app, post, state), REASONS[state]
    resp = register(app.test_client(), invite=code)
    assert resp.status_code == status and resp.get_json() == {"error": reason}
    with app.app_context():
        assert User.query.count() == 1


def test_an_invite_is_checked_and_counted_while_sign_up_is_open_too(app, post, admin):
    made = make(post)
    assert register(app.test_client(), invite=made["code"]).status_code == 201
    assert uses(app, made) == 1
    resp = register(app.test_client(), email="b@example.com", invite=spoiled(app, post, "revoked"))
    assert resp.status_code == 410


def test_an_invite_takes_as_many_people_as_it_says(app, post, admin):
    post("/admin/registration", {"open": False})
    made = make(post, max_uses=2)
    for n in range(2):
        assert register(app.test_client(), email=f"p{n}@example.com", invite=made["code"]).status_code == 201
    resp = register(app.test_client(), email="p3@example.com", invite=made["code"])
    assert resp.status_code == 410 and resp.get_json() == {"error": "This invite link has been used up."}
    assert uses(app, made) == 2


def test_a_refused_sign_up_takes_no_use(app, post, admin):
    made = make(post, max_uses=1)
    assert register(app.test_client(), email="admin@example.com", invite=made["code"]).status_code == 409
    assert uses(app, made) == 0


def test_the_last_use_goes_to_one_person_only(app, post, admin):
    """Between the check and the count, someone else took the last use."""
    made = make(post, max_uses=1)
    with app.test_request_context():
        row = db.session.get(Invite, made["id"])
        assert invites.door(made["code"]) is row
        row.uses = 1
        db.session.commit()
        with pytest.raises(Refused) as refused:
            invites.count(row)
        assert refused.value.status == 410


# ———— joining with a passport ————


def test_a_passport_joins_a_closed_server_with_an_invite(app, people, visitor):
    ada, _ = people
    ada.ok("POST", "/admin/homes", {"policy": "any"})
    ada.ok("POST", "/admin/registration", {"open": False})
    made = ada.ok("POST", "/admin/invites", {"max_uses": 5})["invite"]
    client = app.test_client()
    refused = visitor.join(client)
    assert refused.status_code == 403 and refused.get_json() == {"error": CLOSED}
    assert visitor.join(client, invite="nope-not-a-code").status_code == 404
    assert visitor.join(client, invite=made["code"]).status_code == 201
    assert uses(app, made) == 1
    assert visitor.join(client, invite=made["code"]).status_code == 201, "signing in again"
    assert uses(app, made) == 1, "only someone new takes a use"


def test_an_invite_does_not_open_a_server_to_other_homes(app, people, visitor):
    ada, _ = people
    made = ada.ok("POST", "/admin/invites", {})["invite"]
    resp = visitor.join(app.test_client(), invite=made["code"])
    assert resp.status_code == 403 and "does not take accounts from home.example" in resp.get_json()["error"]
    assert uses(app, made) == 0
