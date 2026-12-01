"""The audit log, as Discord's: who did what to whom, kept as metadata the
server already sees, and read in the app's Server settings > Audit Log by
anyone with View Audit Log. A route that changes the server calls record()
before it commits."""

import json

from flask import Blueprint, jsonify, request
from flask_login import current_user, login_required

from . import permissions
from .i18n import _
from .models import AuditEntry, db
from .models.base import iso
from .validation import refuse

bp = Blueprint("audit", __name__, url_prefix="/api/v1")

PAGE = 50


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
