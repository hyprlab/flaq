"""Kicks, bans and timeouts: who may, what each closes, coming back through
an invite after a kick but not a ban, pruning, and the audit log."""

from flaq.models import Message, User, db

from .core_support import query, team


def roles_to(app, admin, user_id: int, *names: str) -> None:
    """A role for user_id with these permissions, made by the admin."""
    from flaq import permissions

    role = admin.ok(
        "POST", "/api/v1/roles", {"name": "mods", "permissions": permissions.bits(" ".join(names))}
    )
    admin.ok("PUT", f"/api/v1/users/{user_id}/roles", {"role_ids": [role["role"]["id"]]})


def sign_in(person, invite=None) -> int:
    auth, _ = person.keys.auth()
    body = {"email": person.email, "auth": auth, "device": "tests", "invite": invite}
    return person.client.post("/api/v1/auth/token", json=body, headers={"X-CSRF": person.csrf}).status_code


def test_a_kick_signs_out_and_an_invite_lets_them_back(app):
    ada, grace, alan = team(app, 3)
    assert "Kick Members" in grace.refused("POST", f"/api/v1/users/{alan.id}/kick", {}, 403)
    ada.ok("POST", f"/api/v1/users/{alan.id}/kick", {"reason": "spam"})
    assert alan.call("GET", "/api/v1/me").status_code == 401
    assert sign_in(alan) == 403
    code = ada.ok("POST", "/api/v1/invites", {"days": 1})["invite"]["code"]
    assert sign_in(alan, code) == 201
    (row,) = query(app, User, id=alan.id)
    assert row.is_active and row.kicked_at is None
    entries = ada.ok("GET", "/api/v1/audit?action=member.kick")["entries"]
    assert entries[0]["target_id"] == alan.id and entries[0]["details"] == {"reason": "spam"}


def test_a_ban_keeps_them_out_and_can_delete_what_they_said(app):
    ada, grace = team(app)
    said = grace.say(grace.channel("general")["id"], "something")
    ada.ok("POST", f"/api/v1/users/{grace.id}/ban", {"reason": "abuse", "delete_hours": 24})
    (msg,) = query(app, Message, id=said["id"])
    assert msg.deleted_at is not None
    code = ada.ok("POST", "/api/v1/invites", {"days": 1})["invite"]["code"]
    assert sign_in(grace, code) == 403
    assert [b["user_id"] for b in ada.ok("GET", "/api/v1/bans")["bans"]] == [grace.id]
    ada.ok("DELETE", f"/api/v1/bans/{grace.id}")
    assert sign_in(grace, code) == 201
    assert ada.refused("POST", f"/api/v1/users/{grace.id}/ban", {"delete_hours": 5}) == (
        "Choose how much of what they said to delete."
    )


def test_no_one_acts_on_their_equals_or_themselves(app):
    ada, grace, alan = team(app, 3)
    roles_to(app, ada, grace.id, "kick_members")
    assert "yourself" in grace.refused("POST", f"/api/v1/users/{grace.id}/kick", {})
    assert "as high" in grace.refused("POST", f"/api/v1/users/{ada.id}/kick", {}, 403)
    grace.ok("POST", f"/api/v1/users/{alan.id}/kick", {})


def test_a_timeout_lets_them_read_not_post(app):
    ada, grace = team(app)
    general = grace.channel("general")["id"]
    said = ada.say(general, "hello")
    until = ada.ok("PUT", f"/api/v1/users/{grace.id}/timeout", {"minutes": 60})["timeout_until"]
    assert grace.ok("GET", f"/api/v1/users/{grace.id}")["user"]["timeout_until"] == until
    resp = grace.call("POST", f"/api/v1/conversations/{general}/messages", grace.sealed(general, "hi"))
    assert resp.status_code == 403 and "timed out" in resp.get_json()["error"]
    assert "timed out" in grace.refused(
        "POST", f"/api/v1/messages/{said['id']}/reactions", {"emoji": "👍"}, 403
    )
    grace.history(general)
    grace.say(grace.dm(ada)["id"], "still here")  # direct messages stay open
    assert (
        ada.refused("PUT", f"/api/v1/users/{grace.id}/timeout", {"minutes": 7})
        == "Choose how long the timeout lasts."
    )
    ada.ok("PUT", f"/api/v1/users/{grace.id}/timeout", {"minutes": None})
    grace.say(general, "back")


def test_prune_kicks_the_quiet_without_roles(app):
    from datetime import timedelta

    from flaq.models import utcnow

    ada, grace, alan = team(app, 3)
    with app.app_context():
        for u in User.query.filter(User.id.in_([grace.id, alan.id])):
            u.created_at = utcnow() - timedelta(days=40)
        db.session.commit()
    roles_to(app, ada, alan.id, "add_reactions")
    assert ada.ok("POST", "/api/v1/members/prune", {"days": 30, "dry_run": True})["count"] == 1
    assert ada.ok("POST", "/api/v1/members/prune", {"days": 30})["count"] == 1
    (g,) = query(app, User, id=grace.id)
    assert not g.is_active and g.kicked_at is not None
    assert ada.refused("POST", "/api/v1/members/prune", {"days": 3}) == "Choose 7 or 30 days."


def test_unknown_people_and_rules_with_odd_values(app):
    ada, grace = team(app)
    ada.refused("POST", "/api/v1/users/999/kick", {}, 404)
    ada.refused("PUT", "/api/v1/events/999/interested", None, 404)
    made = ada.ok(
        "POST", "/api/v1/automod", {"name": "", "kind": "mentions", "limit": 500, "exempt_role_ids": "x"}
    )
    assert (made["rule"]["limit"], made["rule"]["exempt_role_ids"], made["rule"]["name"]) == (5, [], "Rule")


def test_the_consoles_moderation_page(app):
    ada, grace = team(app)
    ada.ok("POST", f"/api/v1/users/{grace.id}/ban", {"reason": "spam"})
    page = ada.client.get("/admin/moderation").get_data(as_text=True)
    assert "spam" in page and "Unban" in page and "banned" in page and "Grace" in page
