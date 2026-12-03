"""The server's owner (docs/API.md#administration): the one person who made
it, until they hand it to another admin. They hold the Owner role, and no
other admin can unmake, deactivate or reset the password of them, so a
server always keeps the person who answers for it. Who it is lives in the
`owner_id` setting (permissions.owner_id)."""

from flask import Blueprint, jsonify
from flask_login import current_user

from . import audit, permissions
from .i18n import N_, _
from .models import User, db, set_setting
from .security import admin_required
from .validation import json_body, refuse

bp = Blueprint("owner", __name__, url_prefix="/admin")

OWNER_STAYS = N_("The server's owner stays an admin. They can hand the server to another admin first.")


def spare_owner(user: User, refusal: str) -> None:
    """Refuses `refusal` (marked with N_) when `user` owns the server and
    someone else asks."""
    if user.id == permissions.owner_id() != current_user.id:
        refuse(_(refusal), 403)


@bp.post("/owner")
@admin_required
def transfer():
    """{user_id}: the owner hands the server to another admin, and stays an
    admin themselves."""
    if current_user.id != permissions.owner_id():
        refuse(_("Only the server's owner can hand it on."), 403)
    user_id = json_body().get("user_id")
    user = db.session.get(User, user_id) if type(user_id) is int else None
    if user is None or user.id == current_user.id or not user.is_admin or not user.is_active:
        refuse(_("Choose another admin to own the server."))
    audit.record("server.owner", "user", user.id)
    set_setting(permissions.OWNER, str(user.id))
    permissions.forget()
    from .people_status import publish_user

    publish_user(current_user)
    publish_user(user)
    return jsonify(ok=True, owner_id=user.id)
