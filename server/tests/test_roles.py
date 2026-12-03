"""Roles, permissions and overwrites, and channels' members following them."""

import pytest

from flaq.permissions import BIT, VIEW

from .core_support import drain, listen, team, types


def role(person, **fields) -> dict:
    return person.ok("POST", "/api/v1/roles", fields, 201)["role"]


def test_everyone_starts_with_discords_defaults_and_admins_with_all(app):
    ada, grace = team(app)
    roles = grace.ok("GET", "/api/v1/roles")["roles"]
    assert [r["name"] for r in roles] == ["Owner", "Admin", "@everyone"]
    assert roles[0]["owner"] and roles[1]["admin"] and roles[2]["everyone"]
    mine = grace.ok("GET", "/api/v1/bootstrap")["permissions"]
    assert mine & BIT["send_messages"] and not mine & BIT["manage_channels"]
    assert ada.ok("GET", "/api/v1/bootstrap")["permissions"] & BIT["administrator"]
    general = grace.channel("general")
    assert general["permissions"] & BIT["view_channel"] and general["overwrites"] == []


def _admin_role(person) -> dict:
    return next(r for r in person.ok("GET", "/api/v1/roles")["roles"] if r["admin"])


def test_admins_hold_the_admin_role_which_stays(app):
    ada, grace = team(app)
    admin = _admin_role(ada)
    people = {u["id"]: u for u in grace.ok("GET", "/api/v1/bootstrap")["users"]}
    owner = next(r for r in ada.ok("GET", "/api/v1/roles")["roles"] if r["owner"])
    assert (
        people[ada.id]["role_ids"] == sorted([admin["id"], owner["id"]])
        and people[grace.id]["role_ids"] == []
    )
    assert "can't be deleted" in ada.refused("DELETE", f"/api/v1/roles/{admin['id']}")
    assert "every permission" in ada.refused("PATCH", f"/api/v1/roles/{admin['id']}", {"permissions": 1})
    renamed = ada.ok(
        "PATCH", f"/api/v1/roles/{admin['id']}", {"name": "Hosts", "permissions": admin["permissions"]}
    )
    assert renamed["role"]["name"] == "Hosts"


def test_giving_the_admin_role_makes_an_admin(app):
    ada, grace, alan = team(app, 3)
    admin = _admin_role(ada)["id"]
    assert ada.ok("PUT", f"/api/v1/users/{grace.id}/roles", {"role_ids": [admin]})["role_ids"] == [admin]
    assert grace.ok("GET", "/api/v1/bootstrap")["me"]["is_admin"]
    assert "your own" in grace.refused("PUT", f"/api/v1/users/{grace.id}/roles", {"role_ids": []})
    lead = role(grace, name="Leads", permissions=BIT["administrator"])
    grace.ok("PUT", f"/api/v1/users/{alan.id}/roles", {"role_ids": [lead["id"]]})
    assert "Only an admin" in alan.refused("PUT", f"/api/v1/users/{grace.id}/roles", {"role_ids": []}, 403)
    assert ada.ok("PUT", f"/api/v1/users/{grace.id}/roles", {"role_ids": []})["role_ids"] == []
    assert not grace.ok("GET", "/api/v1/bootstrap")["me"]["is_admin"]


def test_a_role_gives_its_permissions_and_its_holders_show_it(app):
    ada, grace = team(app)
    mods = role(ada, name="Moderators", color=0x5F35F3, hoist=True, permissions=BIT["manage_channels"])
    assert "Manage Roles" in grace.refused("POST", "/api/v1/roles", {"name": "Me"}, 403)
    assert "Manage Channels" in grace.refused("POST", "/api/v1/categories", {"name": "Mine"}, 403)
    conn = listen(app, ada.id)
    drain(conn)
    given = ada.ok("PUT", f"/api/v1/users/{grace.id}/roles", {"role_ids": [mods["id"]]})
    assert given["role_ids"] == [mods["id"]] and "user.updated" in types(conn)
    grace.ok("POST", "/api/v1/categories", {"name": "Mine"}, 201)
    held = next(u for u in ada.ok("GET", "/api/v1/bootstrap")["users"] if u["id"] == grace.id)
    assert held["role_ids"] == [mods["id"]]
    assert "Manage Roles" in grace.refused("PATCH", f"/api/v1/roles/{mods['id']}", {"name": "x"}, 403)


def test_overwrites_decide_who_sees_a_channel_and_so_who_is_in_it(app):
    ada, grace, alan = team(app, 3)
    plans = ada.ok("POST", "/api/v1/channels", {"name": "plans"}, 201)["conversation"]
    url = f"/api/v1/conversations/{plans['id']}"

    def members() -> set[int]:
        return {m["id"] for m in grace.ok("GET", url + "/members")["members"]}

    assert members() == {ada.id, grace.id, alan.id}
    everyone = ada.ok("GET", "/api/v1/roles")["roles"][-1]["id"]
    staff = role(ada, name="Staff")
    ada.ok("PUT", f"/api/v1/users/{grace.id}/roles", {"role_ids": [staff["id"]]})
    hidden = [
        {"role_id": everyone, "allow": 0, "deny": VIEW},
        {"role_id": staff["id"], "allow": VIEW, "deny": 0},
    ]
    ada.ok("PUT", url + "/overwrites", {"overwrites": hidden})
    # Ada is an admin, but the overwrites hide it from her too: she is out,
    # and lets herself in, openly, as anyone with Manage Roles can.
    assert members() == {grace.id}
    alan.refused("GET", url + "/messages", status=404)
    mine = [*hidden, {"user_id": ada.id, "allow": VIEW, "deny": 0}]
    ada.ok("PUT", url + "/overwrites", {"overwrites": mine})
    assert members() == {ada.id, grace.id}


def test_a_private_channel_is_overwrites_and_removing_someone_rotates(app):
    ada, grace = team(app)
    secret = ada.ok(
        "POST", "/api/v1/channels", {"name": "secret", "private": True, "member_ids": [grace.id]}, 201
    )
    conv = secret["conversation"]
    kinds = sorted(
        (o["role_id"] is not None, o["allow"], o["deny"]) for o in ada.channel("secret")["overwrites"]
    )
    assert (True, 0, VIEW) in kinds and (False, VIEW, 0) in kinds
    ada.say(conv["id"], "both")
    ada.ok("DELETE", f"/api/v1/conversations/{conv['id']}/members/{grace.id}")
    assert ada.channel("secret")["needs_rotation"] is True
    grace.refused("GET", f"/api/v1/conversations/{conv['id']}/messages", status=404)


def test_leaving_a_channel_hides_it(app):
    ada, grace = team(app)
    general = grace.channel("general")["id"]
    plans = ada.ok("POST", "/api/v1/channels", {"name": "plans"}, 201)["conversation"]["id"]
    grace.ok("POST", f"/api/v1/conversations/{plans}/leave")
    assert grace.channel("plans")["membership"]["hidden"] is True
    grace.ok("POST", f"/api/v1/conversations/{plans}/join")
    assert grace.channel("plans")["membership"]["hidden"] is False
    assert "cannot be left" in grace.refused("POST", f"/api/v1/conversations/{general}/leave")


def test_roles_are_checked_and_kept_below_your_own(app):
    ada, grace, alan = team(app, 3)
    for bad in ({"name": ""}, {"name": "x" * 101}, {"color": -1}, {"color": "red"}, {"permissions": -1}):
        ada.refused("POST", "/api/v1/roles", {"name": "ok", **bad})
    keeper = role(ada, name="Keeper", permissions=BIT["manage_roles"] | BIT["manage_channels"])
    helper = role(ada, name="Helper")
    admin = _admin_role(ada)["id"]
    top = [next(r["id"] for r in ada.ok("GET", "/api/v1/roles")["roles"] if r["owner"]), admin]
    ada.ok("PUT", "/api/v1/roles/order", {"role_ids": [*top, keeper["id"], helper["id"]]})
    ada.ok("PUT", f"/api/v1/users/{grace.id}/roles", {"role_ids": [keeper["id"]]})
    # Grace manages the roles below hers, with no permission she lacks.
    assert (
        grace.ok("PATCH", f"/api/v1/roles/{helper['id']}", {"name": "Helpers"})["role"]["name"] == "Helpers"
    )
    assert "don't have" in grace.refused(
        "PATCH", f"/api/v1/roles/{helper['id']}", {"permissions": BIT["administrator"]}, 403
    )
    assert "below your highest" in grace.refused(
        "PATCH", f"/api/v1/roles/{keeper['id']}", {"name": "Boss"}, 403
    )
    assert "below your highest" in grace.refused(
        "PUT", f"/api/v1/users/{alan.id}/roles", {"role_ids": [keeper["id"]]}, 403
    )
    grace.ok("PUT", f"/api/v1/users/{alan.id}/roles", {"role_ids": [helper["id"]]})
    assert "below your highest" in grace.refused(
        "PUT", "/api/v1/roles/order", {"role_ids": [*top, helper["id"], keeper["id"]]}, 403
    )
    assert "every role" in ada.refused("PUT", "/api/v1/roles/order", {"role_ids": [keeper["id"]]})
    assert "Choose the roles" in ada.refused("PUT", "/api/v1/users/999/roles", {"role_ids": []}, 404)
    everyone = ada.ok("GET", "/api/v1/roles")["roles"][-1]
    assert "can't be deleted" in ada.refused("DELETE", f"/api/v1/roles/{everyone['id']}")
    assert "can't change" in ada.refused("PATCH", f"/api/v1/roles/{everyone['id']}", {"name": "all"})
    ada.ok(
        "PATCH", f"/api/v1/roles/{everyone['id']}", {"permissions": everyone["permissions"], "hoist": False}
    )
    conn = listen(app, alan.id)
    drain(conn)
    ada.ok("DELETE", f"/api/v1/roles/{helper['id']}")
    assert "roles.changed" in types(conn)
    assert "does not exist" in ada.refused("DELETE", f"/api/v1/roles/{helper['id']}", status=404)


def test_overwrites_are_checked_and_a_categorys_apply_to_its_channels(app):
    ada, grace = team(app)
    work = ada.ok("POST", "/api/v1/categories", {"name": "Work"}, 201)["category"]
    plans = ada.ok("POST", "/api/v1/channels", {"name": "plans", "category_id": work["id"]}, 201)[
        "conversation"
    ]
    url = f"/api/v1/categories/{work['id']}/overwrites"
    everyone = ada.ok("GET", "/api/v1/roles")["roles"][-1]["id"]
    for bad in (
        "all",
        [{"allow": 1}],
        [{"role_id": everyone, "user_id": grace.id}],
        [{"role_id": everyone, "allow": -1}],
    ):
        ada.refused("PUT", url, {"overwrites": bad})
    assert "Manage Roles" in grace.refused("PUT", url, {"overwrites": []}, 403)
    assert "does not exist" in ada.refused("PUT", "/api/v1/categories/99/overwrites", {"overwrites": []}, 404)
    ada.ok("PUT", url, {"overwrites": [{"role_id": everyone, "allow": 0, "deny": VIEW}]})
    grace.refused("GET", f"/api/v1/conversations/{plans['id']}", status=404)
    channel_url = f"/api/v1/conversations/{plans['id']}/overwrites"
    ada.ok("PUT", channel_url, {"overwrites": [{"user_id": grace.id, "allow": VIEW, "deny": 0}]})
    assert grace.channel("plans")["permissions"] & VIEW
    assert "Manage Roles" in grace.refused("PUT", channel_url, {"overwrites": []}, 403)


# A later step's columns, which an older database lacks while this step runs.
LATER_COLUMNS = [
    ("users", "suppress_everyone"),
    ("users", "suppress_roles"),
    ("users", "allow_dms"),
    ("users", "allow_friend_requests"),
    ("memberships", "muted_until"),
]


@pytest.mark.parametrize("older", [False, True])
def test_the_migration_makes_private_channels_overwrites_and_fills_channels(app, older):
    from sqlalchemy import text

    from flaq.migrations import migrate
    from flaq.models import Membership, Overwrite, Role, db

    ada, grace, alan = team(app, 3)
    secret = ada.ok(
        "POST", "/api/v1/channels", {"name": "secret", "private": True, "member_ids": [grace.id]}, 201
    )
    plans = ada.ok("POST", "/api/v1/channels", {"name": "plans"}, 201)["conversation"]["id"]
    with app.app_context():
        Overwrite.query.delete()
        Role.query.delete()
        Membership.query.filter_by(conversation_id=plans, user_id=alan.id).delete()
        db.session.commit()
        if older and db.engine.dialect.name != "sqlite":
            pytest.skip("drops columns the SQLite way")
        for table, column in LATER_COLUMNS if older else []:
            db.session.execute(text(f"ALTER TABLE {table} DROP COLUMN {column}"))
        db.session.commit()
        migrate(app)
        assert Role.query.filter_by(is_default=True).count() == 1
        sees = {
            o.user_id
            for o in Overwrite.query.filter_by(conversation_id=secret["conversation"]["id"])
            if o.user_id
        }
        assert sees == {ada.id, grace.id}
        assert Membership.query.filter_by(conversation_id=plans, user_id=alan.id).count() == 1
