"""The server's owner (owner.py): the admin who made it, whom no other admin
can remove, until they hand the server to another admin."""

from .core_support import team


def _roles(person) -> dict:
    roles = person.ok("GET", "/api/v1/roles")["roles"]
    return {"admin": next(r for r in roles if r["admin"]), "owner": next(r for r in roles if r["owner"])}


def test_other_admins_cannot_remove_the_owner(app):
    ada, grace = team(app)
    roles = _roles(ada)
    assert ada.ok("GET", "/api/v1/bootstrap")["me"]["is_owner"]
    ada.ok("POST", f"/admin/users/{grace.id}/toggle-admin")
    assert not grace.ok("GET", "/api/v1/bootstrap")["me"]["is_owner"]
    assert "stays an admin" in grace.refused("POST", f"/admin/users/{ada.id}/toggle-admin", status=403)
    assert "stays an admin" in grace.refused(
        "PUT", f"/api/v1/users/{ada.id}/roles", {"role_ids": [roles["owner"]["id"]]}, 403
    )
    assert "can't be deactivated" in grace.refused(
        "POST", f"/admin/users/{ada.id}/active", {"active": False}, 403
    )
    assert "own account settings" in grace.refused(
        "POST", f"/admin/users/{ada.id}/password", {"auth": "x" * 64}, 403
    )
    owner = roles["owner"]["id"]
    assert "moves only" in grace.refused("PUT", f"/api/v1/users/{grace.id}/roles", {"role_ids": [owner]})
    assert "can't be deleted" in ada.refused("DELETE", f"/api/v1/roles/{owner}")
    assert "can't change" in ada.refused("PATCH", f"/api/v1/roles/{owner}", {"permissions": 1})


def test_the_owner_hands_the_server_to_another_admin(app):
    ada, grace, alan = team(app, 3)
    owner = _roles(ada)["owner"]["id"]
    ada.ok("POST", f"/admin/users/{grace.id}/toggle-admin")
    assert "another admin" in ada.refused("POST", "/admin/owner", {"user_id": alan.id})
    assert "another admin" in ada.refused("POST", "/admin/owner", {"user_id": ada.id})
    assert "Only the server's owner" in grace.refused("POST", "/admin/owner", {"user_id": grace.id}, 403)
    assert ada.ok("POST", "/admin/owner", {"user_id": grace.id}) == {"ok": True, "owner_id": grace.id}
    people = {u["id"]: u for u in alan.ok("GET", "/api/v1/bootstrap")["users"]}
    assert people[grace.id]["is_owner"] and owner in people[grace.id]["role_ids"]
    assert people[ada.id]["is_admin"] and not people[ada.id]["is_owner"]
    # Ada is an admin like any other now, and Grace may unmake her.
    grace.ok("POST", f"/admin/users/{ada.id}/toggle-admin")
    assert not ada.ok("GET", "/api/v1/bootstrap")["me"]["is_admin"]
    entries = grace.ok("GET", "/api/v1/audit?action=server.owner")["entries"]
    assert [(e["user_id"], e["target_id"]) for e in entries] == [(ada.id, grace.id)]
