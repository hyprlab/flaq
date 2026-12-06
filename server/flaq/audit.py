"""The audit log, as Discord's: who did what to whom, kept as metadata the
server already sees, and read in the app's Server settings > Audit Log by
anyone with View Audit Log. A route that changes the server calls record()
before it commits."""

import json

from flask import Blueprint, jsonify, request
from flask_login import current_user, login_required

from . import permissions
from .i18n import N_, _
from .models import AuditEntry, db
from .models.base import iso
from .validation import refuse

bp = Blueprint("audit", __name__, url_prefix="/api/v1")

PAGE = 50

# What each audit entry's action reads as, after who did it.
ACTIONS = {
    "member.kick": N_("kicked"),
    "member.ban": N_("banned"),
    "member.unban": N_("unbanned"),
    "member.timeout": N_("timed out"),
    "member.prune": N_("pruned members"),
    "member.roles": N_("changed the roles of"),
    "role.create": N_("created the role"),
    "role.update": N_("changed the role"),
    "role.delete": N_("deleted the role"),
    "channel.rename": N_("renamed a channel to"),
    "channel.slowmode": N_("set slowmode in a channel"),
    "emoji.create": N_("added an emoji"),
    "emoji.delete": N_("removed an emoji"),
    "invite.create": N_("made an invite"),
    "invite.revoke": N_("revoked an invite"),
    "invite.vanity": N_("set the vanity code"),
    "bot.create": N_("made the bot"),
    "bot.delete": N_("removed the bot"),
    "webhook.create": N_("made the webhook"),
    "webhook.delete": N_("deleted the webhook"),
    "event.create": N_("created the event"),
    "server.community": N_("changed the community settings"),
    "server.owner": N_("handed the server to"),
    "voice.mute": N_("server muted"),
    "voice.unmute": N_("server unmuted"),
    "voice.deafen": N_("server deafened"),
    "voice.undeafen": N_("server undeafened"),
    "voice.move": N_("moved to another voice channel"),
    "voice.disconnect": N_("disconnected from voice"),
    "channel.voice": N_("changed a voice channel's settings"),
    "sound.create": N_("added a sound"),
    "sound.delete": N_("removed a sound"),
}


def record(action: str, target_type: str = "", target_id: int | None = None, **details) -> None:
    """Adds an entry for the signed-in person's action; the caller commits."""
    shown = {k: v for k, v in details.items() if v not in (None, "")}
    db.session.add(
        AuditEntry(
            user_id=current_user.id if current_user.is_authenticated else None,
            action=action,
            target_type=target_type,
            target_id=target_id,
            details=json.dumps(shown),
        )
    )


def entry_json(e: AuditEntry) -> dict:
    return {
        "id": e.id,
        "user_id": e.user_id,
        "action": e.action,
        "target_type": e.target_type,
        "target_id": e.target_id,
        "details": json.loads(e.details or "{}"),
        "created_at": iso(e.created_at),
    }


@bp.get("/audit")
@login_required
def listing():
    """?user_id= who did it, ?action=, ?before= an entry id: newest first."""
    if not permissions.can(current_user, None, "view_audit_log"):
        refuse(_("You need View Audit Log to see it."), 403)
    rows = AuditEntry.query
    if (user_id := request.args.get("user_id", type=int)) is not None:
        rows = rows.filter_by(user_id=user_id)
    if action := request.args.get("action"):
        rows = rows.filter_by(action=action[:40])
    if (before := request.args.get("before", type=int)) is not None:
        rows = rows.filter(AuditEntry.id < before)
    found = rows.order_by(AuditEntry.id.desc()).limit(PAGE + 1).all()
    return jsonify(entries=[entry_json(e) for e in found[:PAGE]], more=len(found) > PAGE)
