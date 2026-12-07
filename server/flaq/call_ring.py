"""Ringing, in direct and group messages (docs/API.md#calls): starting a
call rings everyone else in the conversation for a minute, as Discord does,
until they join or decline; anyone in the call may ring them again."""

from datetime import timedelta

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import access, call_state, events
from .call_state import active_call, ids, joined
from .i18n import _
from .models import Call, VoiceState, db, utcnow
from .validation import json_body, refuse

bp = Blueprint("call_ring", __name__, url_prefix="/api/v1")

RING = timedelta(seconds=60)


def _call(conv_id: int) -> Call:
    conv, _mine = access.member_conversation(conv_id)
    call = active_call(conv.id) if conv.is_direct else None
    if call is None:
        refuse(_("There is no call here."), 404)
    return call


@bp.post("/calls/<int:conv_id>/ring")
@login_required
def ring(conv_id):
    """Rings again those in the conversation not in the call, or the ones
    named in user_ids."""
    call = _call(conv_id)
    state = db.session.get(VoiceState, current_user.id)
    if state is None or state.call_id != call.id:
        refuse(_("Join the call first."), 403)
    present = {s.user_id for s in VoiceState.query.filter_by(call_id=call.id)}
    members = set(events.member_ids(conv_id)) - present
    wanted = json_body().get("user_ids")
    if isinstance(wanted, list):
        members &= {uid for uid in wanted if type(uid) is int}
    call.ringing, call.rung_at = joined(sorted(members)), utcnow()
    db.session.commit()
    call_state.publish(conv_id)
    return jsonify(ringing=sorted(members))


@bp.post("/calls/<int:conv_id>/decline")
@login_required
def decline(conv_id):
    call = _call(conv_id)
    call.ringing = joined(i for i in ids(call.ringing) if i != current_user.id)
    db.session.commit()
    call_state.publish(conv_id)
    return jsonify(ok=True)


def stop_ringing() -> None:
    """Calls nobody answered within the minute stop ringing."""
    for call in Call.query.filter(
        Call.ended_at.is_(None), Call.ringing != "", Call.rung_at < utcnow() - RING
    ):
        call.ringing = ""
        db.session.commit()
        call_state.publish(call.conversation_id)
