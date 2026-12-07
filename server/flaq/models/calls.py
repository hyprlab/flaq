"""Calls: voice channels, and calls in direct and group messages
(docs/API.md#calls). The media passes through LiveKit, sealed by the apps
with a key the server never holds (docs/ENCRYPTION.md#calls)."""

from .base import db, utcnow


class Call(db.Model):
    """One call in a conversation, from the first person in to the last out.
    key_gen counts the call keys made for it; ringing, in a direct or group
    message, is who is still being rung, ids joined by ":", since rung_at."""

    __tablename__ = "calls"

    id = db.Column(db.Integer, primary_key=True)
    conversation_id = db.Column(
        db.Integer, db.ForeignKey("conversations.id", ondelete="CASCADE"), nullable=False, index=True
    )
    started_by = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"))
    started_at = db.Column(db.DateTime, default=utcnow, nullable=False)
    ended_at = db.Column(db.DateTime)
    key_gen = db.Column(db.Integer, default=0, nullable=False)
    ringing = db.Column(db.String(120), default="", nullable=False)
    rung_at = db.Column(db.DateTime, default=utcnow, nullable=False)
    # Everyone who was ever in it, ids joined by ":", and its line in the
    # history of a direct or group message.
    joined = db.Column(db.String(400), default="", nullable=False)
    message_id = db.Column(db.Integer, db.ForeignKey("messages.id", ondelete="SET NULL"))


class VoiceState(db.Model):
    """One person in a call, from one device: Discord allows one at a time.
    session names their LiveKit participant, so news of an older one leaving
    doesn't end a newer one; confirmed is set when LiveKit sees them."""

    __tablename__ = "voice_states"

    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), primary_key=True)
    call_id = db.Column(db.Integer, db.ForeignKey("calls.id", ondelete="CASCADE"), nullable=False, index=True)
    conversation_id = db.Column(
        db.Integer, db.ForeignKey("conversations.id", ondelete="CASCADE"), nullable=False, index=True
    )
    session = db.Column(db.String(32), nullable=False)
    joined_at = db.Column(db.DateTime, default=utcnow, nullable=False)
    confirmed = db.Column(db.Boolean, default=False, nullable=False)
    self_mute = db.Column(db.Boolean, default=False, nullable=False)
    self_deaf = db.Column(db.Boolean, default=False, nullable=False)
    self_video = db.Column(db.Boolean, default=False, nullable=False)
    self_stream = db.Column(db.Boolean, default=False, nullable=False)
    # Stage channels: in the audience (suppress), and a raised hand.
    suppress = db.Column(db.Boolean, default=False, nullable=False)
    request_to_speak_at = db.Column(db.DateTime)


class VoiceMute(db.Model):
    """A server mute or deafen, which stays with the person from call to call
    until someone with the permission lifts it, as on Discord."""

    __tablename__ = "voice_mutes"

    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), primary_key=True)
    mute = db.Column(db.Boolean, default=False, nullable=False)
    deaf = db.Column(db.Boolean, default=False, nullable=False)


class CallKey(db.Model):
    """The current call key, wrapped for one person in the call: an envelope
    (docs/ENCRYPTION.md#calls) the server passes on and cannot open."""

    __tablename__ = "call_keys"

    call_id = db.Column(db.Integer, db.ForeignKey("calls.id", ondelete="CASCADE"), primary_key=True)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="CASCADE"), primary_key=True)
    gen = db.Column(db.Integer, nullable=False)
    envelope = db.Column(db.Text, nullable=False)


class SoundboardSound(db.Model):
    """A sound for the soundboard: a short clip anyone in a call may play to
    everyone in it, kept like custom emoji, as uploaded."""

    __tablename__ = "soundboard_sounds"

    id = db.Column(db.Integer, primary_key=True)
    name = db.Column(db.String(32), nullable=False)
    emoji = db.Column(db.String(64), default="", nullable=False)
    volume = db.Column(db.Float, default=1.0, nullable=False)
    audio = db.Column(db.LargeBinary, nullable=False)
    mime = db.Column(db.String(40), nullable=False)
    user_id = db.Column(db.Integer, db.ForeignKey("users.id", ondelete="SET NULL"))
    created_at = db.Column(db.DateTime, default=utcnow, nullable=False)
