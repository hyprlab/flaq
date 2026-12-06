"""Server mute, server deafen, moving and disconnecting people in voice, as
Discord has them (docs/API.md#calls), each with its permission and a line
in the audit log. A server mute or deafen stays until lifted; LiveKit is
told at once, so it holds even against an app that ignores it."""

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import audit, call_state, calls, events, livekit_api, permissions
from .i18n import _
from .models import Conversation, User, VoiceMute, VoiceState, db
from .validation import json_body, refuse

bp = Blueprint("voice_moderation", __name__, url_prefix="/api/v1")


def _may(name: str, conv: Conversation | None) -> None:
    if not permissions.can(current_user, conv, name):
        refuse(_("You don't have permission to do that."), 403)


def _apply_mute(user: User, state: VoiceState | None, data: dict) -> None:
    conv = db.session.get(Conversation, state.conversation_id) if state else None
    row = db.session.get(VoiceMute, user.id) or VoiceMute(user_id=user.id)
    for field, name in (("mute", "mute_members"), ("deaf", "deafen_members")):
        if field in data and bool(data[field]) != getattr(row, field):
            _may(name, conv)
            setattr(row, field, bool(data[field]))
            verb = {"mute": ("voice.mute", "voice.unmute"), "deaf": ("voice.deafen", "voice.undeafen")}[field]
            audit.record(verb[0] if data[field] else verb[1], "user", user.id)
    db.session.merge(row)
    db.session.commit()
    if state is not None and conv is not None:
        mic = calls.sources(conv, user, row.mute, state.suppress)
        livekit_api.set_permission(conv.id, call_state.identity(state), mic, not row.deaf)


def _move(user: User, state: VoiceState, channel_id) -> None:
    """To another voice channel, or out (channel_id null). The person's app
    is told where to go and joins it, leaving this call as it does."""
    here = db.session.get(Conversation, state.conversation_id)
    _may("move_members", here)
    if channel_id is None:
        audit.record("voice.disconnect", "user", user.id)
        call_state.leave(state)
        return
    there = db.session.get(Conversation, channel_id) if type(channel_id) is int else None
    if there is None or not there.is_call_channel or not permissions.can(user, there, "view_channel"):
        refuse(_("They can't join that channel."), 404)
    _may("move_members", there)
    audit.record("voice.move", "user", user.id, name=there.name)
    db.session.commit()
    events.to_user(user.id, {"type": "call.move", "conversation_id": there.id})


@bp.patch("/voice/<int:user_id>")
@login_required
def moderate(user_id):
    """{mute, deaf}: server mute or deafen, on or off; channel_id: move them
    to that voice channel, or null to disconnect them."""
    user = db.session.get(User, user_id)
    if user is None:
        refuse(_("That person is not on this server."), 404)
    data = json_body()
    state = db.session.get(VoiceState, user.id)
    if "mute" in data or "deaf" in data:
        _apply_mute(user, state, data)
    if "channel_id" in data:
        if state is None:
            refuse(_("They're not in a voice channel."), 404)
        _move(user, state, data["channel_id"])
    elif state is not None:
        call_state.publish(state.conversation_id)
    return jsonify(ok=True)
