"""Who is in which call, as everyone in the conversation sees it
(docs/API.md#calls): the call's people and their mute, deafen, camera and
stream, sent whole as call.updated whenever any of it changes. LiveKit's
webhooks have the last word on who is connected."""

import json
from datetime import timedelta

from flask import Blueprint, current_app, request

from . import events, livekit_api, messaging
from .models import Call, CallKey, Conversation, Message, User, VoiceMute, VoiceState, db, utcnow
from .models.base import iso

bp = Blueprint("call_state", __name__)

# An app that joined but never reached LiveKit is let go after this.
UNCONFIRMED = timedelta(seconds=60)


def ids(text: str) -> list[int]:
    return [int(i) for i in text.split(":") if i]


def joined(values) -> str:
    return ":".join(str(i) for i in values)


def identity(state: VoiceState) -> str:
    """A participant's name in LiveKit: the person, and which time they joined."""
    return f"{state.user_id}:{state.session}"


def active_call(conv_id: int) -> Call | None:
    return Call.query.filter_by(conversation_id=conv_id, ended_at=None).first()


def mutes(user_ids) -> dict[int, VoiceMute]:
    rows = VoiceMute.query.filter(VoiceMute.user_id.in_(list(user_ids))).all() if user_ids else []
    return {m.user_id: m for m in rows}


def state_json(s: VoiceState, mute: VoiceMute | None, keys_version: int = 0) -> dict:
    """keys_version: the identity the person's call key is wrapped for."""
    return {
        "user_id": s.user_id,
        "keys_version": keys_version,
        "joined_at": iso(s.joined_at),
        "self_mute": s.self_mute,
        "self_deaf": s.self_deaf,
        "self_video": s.self_video,
        "self_stream": s.self_stream,
        "mute": bool(mute and mute.mute),
        "deaf": bool(mute and mute.deaf),
        "suppress": s.suppress,
        "request_to_speak_at": iso(s.request_to_speak_at),
    }


def call_json(call: Call) -> dict:
    states = VoiceState.query.filter_by(call_id=call.id).order_by(VoiceState.joined_at).all()
    found = mutes([s.user_id for s in states])
    users = [s.user_id for s in states]
    versions = dict(db.session.query(User.id, User.keys_version).filter(User.id.in_(users))) if users else {}
    return {
        "id": call.id,
        "conversation_id": call.conversation_id,
        "started_by": call.started_by,
        "started_at": iso(call.started_at),
        "ringing": ids(call.ringing),
        "rung_at": iso(call.rung_at),
        "key_gen": call.key_gen,
        "voice_states": [state_json(s, found.get(s.user_id), versions.get(s.user_id, 0)) for s in states],
    }


def calls_json(user_id: int) -> list[dict]:
    """The calls going on in the conversations this person is in, for bootstrap."""
    from .models import Membership

    mine = db.session.query(Membership.conversation_id).filter_by(user_id=user_id)
    found = Call.query.filter(Call.ended_at.is_(None), Call.conversation_id.in_(mine)).all()
    return [call_json(c) for c in found]


def publish(conv_id: int) -> None:
    call = active_call(conv_id)
    data = call_json(call) if call else None
    events.to_conversation(conv_id, {"type": "call.updated", "conversation_id": conv_id, "call": data})


def leave(state: VoiceState, disconnect: bool = True) -> None:
    """Out of the call, telling LiveKit to let go too unless it said so
    itself; the last one out ends it."""
    conv_id, call_id = state.conversation_id, state.call_id
    if disconnect:
        livekit_api.remove(conv_id, identity(state))
    db.session.delete(state)
    CallKey.query.filter_by(call_id=call_id, user_id=state.user_id).delete()
    db.session.commit()
    if not VoiceState.query.filter_by(call_id=call_id).count():
        end(db.session.get(Call, call_id))
    publish(conv_id)


def end(call: Call | None) -> None:
    """The call is over: its keys go, and in a direct or group message its
    line in the history says how long it lasted and who was in it."""
    if call is None or call.ended_at is not None:
        return
    call.ended_at, call.ringing = utcnow(), ""
    CallKey.query.filter_by(call_id=call.id).delete()
    db.session.commit()
    msg = db.session.get(Message, call.message_id) if call.message_id else None
    if msg is not None:
        seconds = int((call.ended_at - call.started_at).total_seconds())
        msg.event = json.dumps({"type": "call", "seconds": seconds, "joined": ids(call.joined)})
        db.session.commit()
        messaging.updated(msg)


def started(conv: Conversation, call: Call) -> None:
    """A new call in a direct or group message: its line in the history."""
    if conv.is_direct:
        call.message_id = messaging.post_system(conv, call.started_by, {"type": "call"}).id
        db.session.commit()


@bp.post("/internal/livekit")
def livekit_webhook():
    """LiveKit saying who joined and left. A participant whose identity is
    not the person's current one is an older device, already replaced."""
    event = livekit_api.webhook_event(request.headers.get("Authorization", ""), request.get_data())
    if event is None:
        return {"error": "unsigned"}, 401
    kind = event.get("event")
    who = str((event.get("participant") or {}).get("identity", ""))
    user_id, _, session = who.partition(":")
    state = db.session.get(VoiceState, int(user_id)) if user_id.isdigit() else None
    if state is not None and state.session == session:
        if kind == "participant_joined" and not state.confirmed:
            state.confirmed = True
            db.session.commit()
        elif kind == "participant_left":
            leave(state, disconnect=False)
    if kind == "room_finished":
        _finished(str((event.get("room") or {}).get("name", "")))
    return {"ok": True}


def _finished(room: str) -> None:
    conv_id = room.removeprefix("conv-")
    if not conv_id.isdigit() or (call := active_call(int(conv_id))) is None:
        return
    for state in VoiceState.query.filter_by(call_id=call.id, confirmed=True).all():
        db.session.delete(state)
    db.session.commit()
    if not VoiceState.query.filter_by(call_id=call.id).count():
        end(call)
    publish(call.conversation_id)


def reconcile() -> None:
    """Lets go of anyone LiveKit no longer has, as after a restart, when its
    rooms are gone and no webhook said so."""
    if not current_app.config["CALLS"]:
        return
    settled = utcnow() - UNCONFIRMED
    for call in Call.query.filter(Call.ended_at.is_(None)).all():
        present = livekit_api.participants(call.conversation_id)
        if present is None:
            return  # LiveKit can't be asked: change nothing
        gone = [
            s
            for s in VoiceState.query.filter_by(call_id=call.id, confirmed=True)
            if identity(s) not in present and s.joined_at < settled
        ]
        for state in gone:
            leave(state, disconnect=False)


def reap() -> None:
    """Lets go of anyone who joined a minute ago and never reached LiveKit."""
    if not current_app.config["CALLS"]:
        return
    cutoff = utcnow() - UNCONFIRMED
    for state in VoiceState.query.filter(
        VoiceState.confirmed.is_(False), VoiceState.joined_at < cutoff
    ).all():
        leave(state)
