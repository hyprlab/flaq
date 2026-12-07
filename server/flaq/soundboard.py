"""The soundboard, as Discord has it (docs/API.md#soundboard): short sounds
the server keeps, like custom emoji, that anyone in a call with Use
Soundboard plays to everyone in it. A sound is at most 512 KB of MP3, OGG
or WAV; the apps keep it to five seconds and ship sounds of their own too.
Playing one sends call.sound to the people in the call, whose apps play it."""

from flask import Blueprint, Response, abort, jsonify, request, url_for
from flask_login import current_user, login_required

from . import audit, events, permissions
from .i18n import _
from .models import Conversation, SoundboardSound, VoiceState, db
from .validation import json_body, refuse

bp = Blueprint("soundboard", __name__, url_prefix="/api/v1")

MAX_BYTES = 512 * 1024
KINDS = {
    "audio/mpeg": "mp3",
    "audio/ogg": "ogg",
    "audio/wav": "wav",
    "audio/x-wav": "wav",
    "audio/wave": "wav",
}
# The apps' own sounds, which anyone may play by name.
DEFAULTS = ("ding", "tada", "boing", "applause")


def sound_json(s: SoundboardSound) -> dict:
    return {
        "id": s.id,
        "name": s.name,
        "emoji": s.emoji,
        "volume": s.volume,
        "url": url_for("soundboard.audio", sound_id=s.id),
        "user_id": s.user_id,
    }


def sounds_json() -> list[dict]:
    return [sound_json(s) for s in SoundboardSound.query.order_by(SoundboardSound.id).all()]


def _changed() -> None:
    events.publish(None, {"type": "soundboard.changed"})


@bp.get("/soundboard")
@login_required
def listing():
    return jsonify(sounds=sounds_json())


@bp.get("/soundboard/<int:sound_id>")
@login_required
def audio(sound_id):
    s = db.session.get(SoundboardSound, sound_id) or abort(404)
    resp = Response(s.audio, mimetype=s.mime)
    resp.headers["Cache-Control"] = "private, max-age=31536000, immutable"
    return resp


def _volume(raw) -> float:
    try:
        return min(max(float(raw), 0.0), 1.0)
    except (TypeError, ValueError):
        return 1.0


@bp.post("/soundboard")
@login_required
def create():
    """multipart/form-data: "sound", "name", and "emoji" and "volume" (0 to 1)."""
    name = (request.form.get("name") or "").strip()[:32]
    if not name:
        refuse(_("Give the sound a name."))
    upload = request.files.get("sound")
    if upload is None or upload.mimetype not in KINDS:
        refuse(_("Choose an MP3, OGG or WAV file."))
    data = upload.stream.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        refuse(_("Sounds are limited to 512 KB."), 413)
    s = SoundboardSound(
        name=name,
        emoji=(request.form.get("emoji") or "").strip()[:64],
        volume=_volume(request.form.get("volume", 1)),
        audio=data,
        mime=upload.mimetype,
        user_id=current_user.id,
    )
    db.session.add(s)
    audit.record("sound.create", "sound", name=name)
    db.session.commit()
    _changed()
    return jsonify(sound=sound_json(s)), 201


@bp.delete("/soundboard/<int:sound_id>")
@login_required
def delete(sound_id):
    s = db.session.get(SoundboardSound, sound_id)
    if s is None:
        refuse(_("That sound does not exist."), 404)
    if s.user_id != current_user.id and not permissions.can(current_user, None, "manage_emoji"):
        refuse(_("Only the person who added this sound, or an admin, can remove it."), 403)
    audit.record("sound.delete", "sound", name=s.name)
    db.session.delete(s)
    db.session.commit()
    _changed()
    return jsonify(ok=True)


@bp.post("/calls/<int:conv_id>/sound")
@login_required
def play(conv_id):
    """{sound_id} or {default}: plays it to everyone in the call."""
    state = db.session.get(VoiceState, current_user.id)
    if state is None or state.conversation_id != conv_id:
        refuse(_("You're not in this call."), 404)
    conv = db.session.get(Conversation, conv_id)
    if not permissions.can(current_user, conv, "use_soundboard"):
        refuse(_("You don't have permission to use the soundboard here."), 403)
    data = json_body()
    event = {"type": "call.sound", "conversation_id": conv_id, "user_id": current_user.id}
    if data.get("default") in DEFAULTS:
        event["default"] = data["default"]
    elif type(data.get("sound_id")) is int and db.session.get(SoundboardSound, data["sound_id"]):
        event["sound_id"] = data["sound_id"]
    else:
        refuse(_("That sound does not exist."), 404)
    present = [uid for (uid,) in db.session.query(VoiceState.user_id).filter_by(call_id=state.call_id)]
    events.publish(present, event)
    return jsonify(ok=True)
