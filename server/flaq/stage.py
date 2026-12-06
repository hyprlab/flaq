"""Stage channels, as Discord has them (docs/API.md#calls): the audience
listens, speakers speak. Joining a stage puts you in the audience unless you
moderate it (Manage Channels, Mute Members and Move Members there); the
audience raises a hand to ask to speak, and moderators invite people up or
move them back down. LiveKit is told at once, so the audience can't send
even from an app that ignores it. The channel's status is the stage's topic."""

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import call_state, livekit_api, permissions
from .i18n import _
from .models import Conversation, User, VoiceState, db, utcnow
from .validation import json_body, refuse

bp = Blueprint("stage", __name__, url_prefix="/api/v1")

MODERATING = ("manage_channels", "mute_members", "move_members")


def moderates(user, conv: Conversation) -> bool:
    return all(permissions.can(user, conv, name) for name in MODERATING)


def _stage_state(conv_id: int, user_id: int) -> tuple[Conversation, VoiceState]:
    conv = db.session.get(Conversation, conv_id)
    state = db.session.get(VoiceState, user_id)
    if conv is None or conv.channel_type != "stage" or state is None or state.conversation_id != conv_id:
        refuse(_("They're not on this stage."), 404)
    return conv, state


def _tell_livekit(conv: Conversation, state: VoiceState) -> None:
    from .calls import sources

    user = db.session.get(User, state.user_id)
    mute = call_state.mutes([user.id]).get(user.id)
    allowed = sources(conv, user, bool(mute and mute.mute), state.suppress)
    livekit_api.set_permission(conv.id, call_state.identity(state), allowed, not (mute and mute.deaf))


@bp.post("/calls/<int:conv_id>/hand")
@login_required
def hand(conv_id):
    """{raised}: in the audience, asking to speak, or not any more."""
    conv, state = _stage_state(conv_id, current_user.id)
    raised = bool(json_body().get("raised"))
    if raised and not permissions.can(current_user, conv, "request_to_speak"):
        refuse(_("You don't have permission to ask to speak here."), 403)
    state.request_to_speak_at = utcnow() if raised and state.suppress else None
    db.session.commit()
    call_state.publish(conv_id)
    return jsonify(ok=True)


@bp.patch("/calls/<int:conv_id>/speakers/<int:user_id>")
@login_required
def speaker(conv_id, user_id):
    """{speaker}: up on the stage, or down to the audience. Anyone may step
    down; bringing someone up, or moving someone else, is a moderator's."""
    conv, state = _stage_state(conv_id, user_id)
    up = bool(json_body().get("speaker"))
    stepping_down = user_id == current_user.id and not up
    if not stepping_down and not moderates(current_user, conv):
        refuse(_("Only the stage's moderators can do that."), 403)
    state.suppress, state.request_to_speak_at = not up, None
    db.session.commit()
    _tell_livekit(conv, state)
    call_state.publish(conv_id)
    return jsonify(ok=True)
