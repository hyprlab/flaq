"""/api/v1 routes for roles and overwrites (docs/API.md#roles): making,
changing, ordering and removing roles, giving them to people, and the
overwrites on a category or channel. Someone with Manage Roles changes only
the roles below their own highest, and grants no permission they lack; an
admin, or anyone with Administrator, changes any. Each change publishes
`roles.changed`, and the channels' members follow who may now see them.
"""

from flask import Blueprint, jsonify
from flask_login import current_user, login_required
from sqlalchemy import func

from . import access, audit, events, permissions
from .i18n import _
from .models import Category, MemberRole, Overwrite, Role, User, db
from .owner import OWNER_STAYS, spare_owner
from .serialize import overwrite_json
from .validation import json_body, refuse

bp = Blueprint("roles", __name__, url_prefix="/api/v1")

MAX_ROLES = 250


def role_json(r: Role) -> dict:
    return {
        "id": r.id,
        "name": r.name,
        "color": r.color,
        "position": r.position,
        "hoist": r.hoist,
        "mentionable": r.mentionable,
        "permissions": r.permissions,
        "everyone": r.is_default,
        "admin": r.is_admin_role,
        "owner": r.is_owner_role,
    }


def roles_json() -> list[dict]:
    permissions.everyone()
    permissions.owner_role()
    return [role_json(r) for r in Role.query.order_by(Role.position.desc(), Role.id)]


def top_position(user: User) -> int:
    """The position of the person's highest role; everything for an admin."""
    if permissions.server(user) & permissions.BIT["administrator"] or user.is_admin:
        return 1 << 30
    mine = permissions.role_ids(user.id)
    if not mine:
        return 0
    return db.session.query(func.max(Role.position)).filter(Role.id.in_(mine)).scalar() or 0


def _manager() -> int:
    """The caller may manage roles: the position below which they may."""
    if not permissions.can(current_user, None, "manage_roles"):
        refuse(_("You need Manage Roles to do that."), 403)
    return top_position(current_user)


def _role(role_id: int, below: int) -> Role:
    r = db.session.get(Role, role_id)
    if r is None:
        refuse(_("That role does not exist."), 404)
    if r.position >= below and not r.is_default:
        refuse(_("You can only change roles below your highest."), 403)
    return r


def _bits(raw) -> int:
    """Permissions as a number, of those the caller has themselves."""
    if type(raw) is not int or raw < 0 or raw & ~permissions.ALL:
        refuse(_("Those are not permissions this server knows."))
    if raw & ~permissions.server(current_user):
        refuse(_("You can't give a permission you don't have."), 403)
    return raw


def _apply(r: Role, data: dict) -> None:
    if "name" in data:
        name = data["name"].strip() if isinstance(data["name"], str) else ""
        if not name or len(name) > 100 or r.is_default:
            refuse(_("A role's name has up to 100 characters; @everyone's can't change."))
        r.name = name
    if "color" in data:
        if type(data["color"]) is not int or not 0 <= data["color"] <= 0xFFFFFF:
            refuse(_("A color is a number from 0 to 0xFFFFFF."))
        r.color = data["color"]
    for flag in ("hoist", "mentionable"):
        if flag in data:
            setattr(r, flag, bool(data[flag]))
    if "permissions" in data and data["permissions"] != r.permissions:
        if r.is_admin_role or r.is_owner_role:
            refuse(_("Admins have every permission; the Admin and Owner roles' can't change."))
        r.permissions = _bits(data["permissions"])


def _changed(sync: bool = True) -> None:
    db.session.commit()
    events.publish(None, {"type": "roles.changed"})
    if sync:
        permissions.sync()


@bp.get("/roles")
@login_required
def listing():
    return jsonify(roles=roles_json())


@bp.post("/roles")
@login_required
def create():
    below = _manager()
    if Role.query.count() >= MAX_ROLES:
        refuse(_("A server has at most %(n)d roles.") % {"n": MAX_ROLES})
    r = Role(name="new role", position=1, permissions=0)
    _apply(r, {"name": "new role", **json_body()})
    # New roles start just above @everyone, as in Discord.
    Role.query.filter(Role.position >= 1).update({"position": Role.position + 1})
    if r.position >= below:
        refuse(_("You can only change roles below your highest."), 403)
    db.session.add(r)
    db.session.flush()
    audit.record("role.create", "role", r.id, name=r.name)
    _changed(sync=False)
    return jsonify(role=role_json(r)), 201


@bp.patch("/roles/<int:role_id>")
@login_required
def change(role_id):
    r = _role(role_id, _manager())
    _apply(r, json_body())
    audit.record("role.update", "role", r.id, name=r.name)
    _changed()
    return jsonify(role=role_json(r))


@bp.delete("/roles/<int:role_id>")
@login_required
def delete(role_id):
    r = _role(role_id, _manager())
    if r.is_default:
        refuse(_("@everyone can't be deleted."))
    if r.is_admin_role:
        refuse(_("The Admin role can't be deleted: it is whoever is an admin."))
    if r.is_owner_role:
        refuse(_("The Owner role can't be deleted: it is whoever owns the server."))
    audit.record("role.delete", "role", r.id, name=r.name)
    db.session.delete(r)
    _changed()
    return jsonify(ok=True)


@bp.put("/roles/order")
@login_required
def order():
    """{role_ids}: every role but @everyone, highest first."""
    below = _manager()
    ids = json_body().get("role_ids")
    roles = {r.id: r for r in Role.query.filter_by(is_default=False)}
    if not isinstance(ids, list) or sorted(ids) != sorted(roles):
        refuse(_("Send every role but @everyone, in order."))
    for position, role_id in enumerate(reversed(ids), start=1):
        if roles[role_id].position != position and (roles[role_id].position >= below or position >= below):
            refuse(_("You can only change roles below your highest."), 403)
        roles[role_id].position = position
    _changed(sync=False)
    return jsonify(roles=roles_json())


@bp.put("/users/<int:user_id>/roles")
@login_required
def assign(user_id):
    """{role_ids}: the roles this person holds now."""
    below = _manager()
    user = db.session.get(User, user_id)
    ids = json_body().get("role_ids")
    if user is None or not isinstance(ids, list) or not all(type(i) is int for i in ids):
        refuse(_("Choose the roles for someone on this server."), 404)
    held = permissions.role_ids(user.id)
    for role_id in set(ids) ^ held:
        _role(role_id, below)
    admin, owner = permissions.admin_role().id, permissions.owner_role().id
    if (owner in ids) != (owner in held):
        refuse(_("The Owner role moves only when the owner hands the server to another admin."))
    if (admin in ids) != user.is_admin:
        _make_admin(user, admin in ids)
    MemberRole.query.filter_by(user_id=user.id).delete()
    for role_id in sorted(set(ids) - {admin, owner}):
        if not db.session.get(Role, role_id).is_default:
            db.session.add(MemberRole(user_id=user.id, role_id=role_id))
    audit.record(
        "member.roles", "user", user.id, added=sorted(set(ids) - held), removed=sorted(held - set(ids))
    )
    db.session.commit()
    from .people_status import publish_user

    publish_user(user)
    permissions.sync(user_ids=[user.id])
    return jsonify(role_ids=sorted(permissions.role_ids(user.id)))


def _make_admin(user: User, admin: bool) -> None:
    """Giving the Admin role makes an admin, and taking it unmakes one: only
    an admin may, and not of themselves, as in the admin console."""
    if not current_user.is_admin:
        refuse(_("Only an admin can make or unmake admins."), 403)
    if user.id == current_user.id:
        refuse(_("You cannot change your own admin status."))
    if not admin:
        spare_owner(user, OWNER_STAYS)
    user.is_admin = admin
    permissions.forget()


def _overwrites(raw) -> list[Overwrite]:
    if not isinstance(raw, list) or len(raw) > 100 or not all(isinstance(o, dict) for o in raw):
        refuse(_("Send the overwrites as a list."))
    out = []
    for o in raw:
        role_id, user_id = o.get("role_id"), o.get("user_id")
        if (role_id is None) == (user_id is None):
            refuse(_("Each overwrite is for one role or one person."))
        bits = [o.get("allow", 0), o.get("deny", 0)]
        if not all(type(b) is int and 0 <= b <= permissions.ALL for b in bits):
            refuse(_("Those are not permissions this server knows."))
        out.append(Overwrite(role_id=role_id, user_id=user_id, allow=bits[0], deny=bits[1]))
    return out


@bp.put("/conversations/<int:conv_id>/overwrites")
@login_required
def channel_overwrites(conv_id):
    """{overwrites: [{role_id or user_id, allow, deny}]}: all of the channel's."""
    conv = access.manageable_conversation(conv_id)
    if conv.is_direct or not permissions.can(current_user, conv, "manage_roles"):
        refuse(_("You need Manage Roles in this channel to change who may do what in it."), 403)
    rows = _overwrites(json_body().get("overwrites"))
    Overwrite.query.filter_by(conversation_id=conv.id).delete()
    for row in rows:
        row.conversation_id = conv.id
        db.session.add(row)
    db.session.commit()
    permissions.sync(conv_ids=[conv.id])
    from .channels import conversation_event

    conversation_event(conv)
    return jsonify(overwrites=[overwrite_json(o) for o in rows])


@bp.put("/categories/<int:category_id>/overwrites")
@login_required
def category_overwrites(category_id):
    if not permissions.can(current_user, None, "manage_roles"):
        refuse(_("You need Manage Roles to do that."), 403)
    category = db.session.get(Category, category_id)
    if category is None:
        refuse(_("That category does not exist."), 404)
    rows = _overwrites(json_body().get("overwrites"))
    Overwrite.query.filter_by(category_id=category.id).delete()
    for row in rows:
        row.category_id = category.id
        db.session.add(row)
    _changed()
    return jsonify(overwrites=[overwrite_json(o) for o in rows])
