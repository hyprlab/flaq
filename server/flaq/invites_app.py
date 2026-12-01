"""Invite links from the apps (docs/API.md#invites): anyone with Create
Invite makes links that land in a channel, sees and revokes their own, and
someone with Manage Server sees everyone's and sets the server's vanity
code, its own short link that never runs out. The links work as the
console's (invites.py)."""

import re
from datetime import timedelta

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import audit, permissions
from .i18n import N_, _
from .invites import LIFETIMES, MAX_USES, VANITY, invite_json
from .models import Invite, db, utcnow
from .validation import bounded_int, json_body, refuse

bp = Blueprint("invites_app", __name__)


VANITY_RE = re.compile(r"^[a-z0-9][a-z0-9-]{2,31}$")


def _inviter():
    if not permissions.can(current_user, None, "create_invite"):
        refuse(_("You need Create Invite to do that."), 403)
    return permissions.can(current_user, None, "manage_server")


@bp.get("/api/v1/invites")
@login_required
def mine():
    """Links usable now: all of them for Manage Server, else your own."""
    everyone = _inviter()
    rows = Invite.query.filter(Invite.revoked_at.is_(None))
    if not everyone:
        rows = rows.filter_by(created_by=current_user.id)
    return jsonify(invites=[invite_json(i) for i in rows.order_by(Invite.id.desc()) if i.state() == "usable"])


@bp.post("/api/v1/invites")
@login_required
def make():
    """{days, max_uses, channel_id}: as the console's, landing in a channel."""
    _inviter()
    data = json_body()
    days = data.get("days", 7)
    if isinstance(days, bool) or days not in LIFETIMES:
        refuse(_("Choose when the link stops working."))
    uses = data.get("max_uses")
    channel = data.get("channel_id") if type(data.get("channel_id")) is int else None
    invite = Invite(
        created_by=current_user.id,
        expires_at=utcnow() + timedelta(days=days) if days else None,
        max_uses=None if uses in (None, "") else bounded_int(uses, 1, MAX_USES, N_("The number of uses")),
        channel_id=channel,
    )
    db.session.add(invite)
    db.session.flush()
    audit.record("invite.create", "invite", invite.id)
    db.session.commit()
    return jsonify(invite=invite_json(invite)), 201


@bp.delete("/api/v1/invites/<int:invite_id>")
@login_required
def take_back(invite_id):
    everyone = _inviter()
    invite = db.get_or_404(Invite, invite_id)
    if invite.created_by != current_user.id and not everyone:
        refuse(_("You can only revoke your own invites."), 403)
    invite.revoked_at = invite.revoked_at or utcnow()
    audit.record("invite.revoke", "invite", invite.id)
    db.session.commit()
    return jsonify(ok=True)


@bp.put("/api/v1/invites/vanity")
@login_required
def vanity():
    """{code}: the server's own short invite, which never runs out; empty removes it."""
    if not _inviter():
        refuse(_("You need Manage Server to do that."), 403)
    code = str(json_body().get("code") or "").strip().lower()
    if code and not VANITY_RE.match(code):
        refuse(_("Use 3 to 32 lower-case letters, numbers and dashes."))
    same = Invite.query.filter_by(code=code).first() if code else None
    if same is not None and same.label != VANITY:
        refuse(_("That code is taken."), 409)
    Invite.query.filter(Invite.label == VANITY, Invite.code != code).update({"revoked_at": utcnow()})
    made = same
    if same is not None:
        same.revoked_at = None
    elif code:
        made = Invite(code=code, label=VANITY, created_by=current_user.id)
        db.session.add(made)
    audit.record("invite.vanity", code=code or None)
    db.session.commit()
    return jsonify(invite=invite_json(made) if made else None)
