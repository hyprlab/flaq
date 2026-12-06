"""Joining and leaving calls, your own mute and deafen, and the call key
(docs/API.md#calls): voice and stage channels, and direct and group
messages. Joining answers with a LiveKit token the app connects with, through
the relay at /rtc (rtc_proxy.py)."""

import json
import secrets

from flask import Blueprint, current_app, jsonify
from flask_login import current_user, login_required

from . import access, call_state, epochs, events, livekit_api, permissions, stage
from .call_state import active_call, ids, joined
from .i18n import _
from .models import Call, CallKey, Conversation, User, VoiceState, db
from .moderation import check_not_timed_out
from .validation import json_body, refuse

bp = Blueprint("calls", __name__, url_prefix="/api/v1")

SELF = ("self_mute", "self_deaf", "self_video", "self_stream")
# Cameras on at once in one call, as Discord allows.
MOST_CAMERAS = 25


def _callable(conv_id: int) -> Conversation:
    """A conversation the person may join a call in, now."""
    if not current_app.config["CALLS"]:
        refuse(_("Calls are turned off on this server."), 403)
    conv, _mine = access.member_conversation(conv_id)
    if not (conv.is_direct or conv.is_call_channel):
        refuse(_("This is not a voice channel."))
    if conv.archived_at is not None:
        refuse(_("This channel is archived."), 403)
    if not permissions.can(current_user, conv, "connect"):
        refuse(_("You don't have permission to join this channel."), 403)
    check_not_timed_out()
    return conv


def sources(conv: Conversation, user, muted: bool, suppressed: bool = False) -> list[str]:
    """What the person may send in this call, by their permissions: nothing
    from a stage's audience."""
    if suppressed:
        return []
    found = ["microphone"] if permissions.can(user, conv, "speak") and not muted else []
    if permissions.can(user, conv, "stream"):
        found += ["camera", "screen_share", "screen_share_audio"]
    return found


def _room_for(conv: Conversation) -> Call:
    """The call going on, or a new one. The conversation's row is locked
    first, so two people starting a call at once start one."""
    db.session.query(Conversation).filter_by(id=conv.id).with_for_update().one()
    call = active_call(conv.id)
    if call is not None:
        bound = conv.user_limit and not permissions.can(current_user, conv, "move_members")
        if bound and VoiceState.query.filter_by(call_id=call.id).count() >= conv.user_limit:
            refuse(_("This channel is full."), 403)
        return call
    others = [uid for uid in (conv.dm_key or "").split(":") if uid and int(uid) != current_user.id]
    call = Call(conversation_id=conv.id, started_by=current_user.id, ringing=":".join(others))
    db.session.add(call)
    db.session.flush()
    return call


@bp.get("/calls")
@login_required
def listing():
    """The calls going on in your conversations, as bootstrap has them: for
    an app catching up after its socket was away."""
    return jsonify(calls=call_state.calls_json(current_user.id))


@bp.post("/calls/<int:conv_id>/join")
@login_required
def join(conv_id):
    """Into the call, from this device; out of any other call, or the same
    call on another device, first, as Discord allows one at a time."""
    conv = _callable(conv_id)
    data = json_body()
    if (old := db.session.get(VoiceState, current_user.id)) is not None:
        call_state.leave(old)
    call = _room_for(conv)
    new = call.key_gen == 0 and not VoiceState.query.filter_by(call_id=call.id).count()
    state = VoiceState(
        user_id=current_user.id,
        call_id=call.id,
        conversation_id=conv.id,
        session=secrets.token_hex(8),
        self_mute=bool(data.get("self_mute")),
        self_deaf=bool(data.get("self_deaf")),
        # A stage's audience listens; its moderators come in as speakers.
        suppress=conv.channel_type == "stage" and not stage.moderates(current_user, conv),
    )
    db.session.add(state)
    call.ringing = joined(i for i in ids(call.ringing) if i != current_user.id)
    if conv.is_direct and current_user.id not in ids(call.joined):
        call.joined = joined([*ids(call.joined), current_user.id])
    db.session.commit()
    if new:
        call_state.started(conv, call)
    call_state.publish(conv.id)
    mute = call_state.mutes([current_user.id]).get(current_user.id)
    token = livekit_api.join_token(
        conv.id,
        call_state.identity(state),
        sources(conv, current_user, bool(mute and mute.mute), state.suppress),
        not (mute and mute.deaf),
    )
    return jsonify(call=call_state.call_json(call), token=token, identity=call_state.identity(state))


def _mine(conv_id: int) -> VoiceState:
    state = db.session.get(VoiceState, current_user.id)
    if state is None or state.conversation_id != conv_id:
        refuse(_("You're not in this call."), 404)
    return state


@bp.post("/calls/<int:conv_id>/leave")
@login_required
def leave(conv_id):
    call_state.leave(_mine(conv_id))
    return jsonify(ok=True)


@bp.patch("/calls/<int:conv_id>/state")
@login_required
def update_state(conv_id):
    """Your own mute, deafen, camera and stream, as the others see them."""
    state, data = _mine(conv_id), json_body()
    if data.get("self_video") and not state.self_video:
        on = VoiceState.query.filter_by(call_id=state.call_id, self_video=True).count()
        if on >= MOST_CAMERAS:
            refuse(
                _("%(n)s cameras are on in this call already, the most there can be.") % {"n": MOST_CAMERAS},
                403,
            )
    for field in SELF:
        if field in data:
            setattr(state, field, bool(data[field]))
    db.session.commit()
    call_state.publish(conv_id)
    return jsonify(ok=True)


@bp.get("/calls/<int:conv_id>/key")
@login_required
def my_key(conv_id):
    """The current call key, wrapped for you: for an app that missed call.key."""
    state = _mine(conv_id)
    row = db.session.get(CallKey, (state.call_id, current_user.id))
    if row is None:
        refuse(_("There is no key for you yet."), 404)
    return jsonify(call_id=row.call_id, gen=row.gen, envelope=json.loads(row.envelope))


@bp.post("/calls/<int:conv_id>/keys")
@login_required
def new_key(conv_id):
    """A new call key, made by someone in the call and wrapped for each
    person in it: the generation after the current one, for exactly the
    people in the call now, or it is refused and the maker tries again."""
    state, data = _mine(conv_id), json_body()
    call = db.session.query(Call).filter_by(id=state.call_id).with_for_update().one()
    keys = data.get("keys") if isinstance(data.get("keys"), dict) else {}
    present = {s.user_id for s in VoiceState.query.filter_by(call_id=call.id)}
    if data.get("gen") != call.key_gen + 1:
        refuse(_("Someone else changed the call key first."), 409)
    if {str(uid) for uid in present} != set(keys):
        refuse(_("The people in the call changed; make the key again."), 409)
    versions = dict(db.session.query(User.id, User.keys_version).filter(User.id.in_(present)))
    sealed = {uid: epochs.clean_envelope(keys[str(uid)], versions[uid]) for uid in present}
    CallKey.query.filter_by(call_id=call.id).delete()
    for uid, env in sealed.items():
        db.session.add(CallKey(call_id=call.id, user_id=uid, gen=call.key_gen + 1, envelope=env))
    call.key_gen += 1
    db.session.commit()
    for uid, env in sealed.items():
        event = {"type": "call.key", "conversation_id": conv_id, "call_id": call.id, "gen": call.key_gen}
        events.to_user(uid, {**event, "envelope": json.loads(env)})
    return jsonify(gen=call.key_gen)
