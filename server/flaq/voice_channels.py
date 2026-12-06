"""A voice or stage channel's own settings (docs/API.md#calls): the audio
bitrate, how many may join, the camera quality, and the status anyone
allowed may set while they're in it. The rest of a channel's settings are
channels.py's."""

from . import audit, channels
from .i18n import N_, _
from .models import Conversation, VoiceState, db, int_setting
from .validation import bounded_int, refuse

FIELDS = {"bitrate", "user_limit", "video_quality", "voice_status"}
VIDEO_QUALITIES = ("auto", "full")
MAX_STATUS = 500


def max_bitrate() -> int:
    """The highest bitrate a channel may have, in kbps: an admin setting."""
    return int_setting("max_voice_kbps", 384)


def stream_limits() -> dict:
    """Go Live's highest resolution (lines: 720, 1080, 1440 or 2160) and frame
    rate (15, 30 or 60), admin settings, both the most by default."""
    return {
        "stream_height": int_setting("max_stream_height", 2160),
        "stream_fps": int_setting("max_stream_fps", 60),
    }


def _check(conv: Conversation, mine, data: dict) -> set[str]:
    """Who may change what: Manage Channels for the settings; the status,
    anyone in the call with Set Voice Channel Status, or a manager."""
    from . import access, permissions

    if not conv.is_call_channel:
        refuse(_("Only voice and stage channels have these settings."))
    settings = (FIELDS - {"voice_status"}) & data.keys()
    if settings:
        access.require_manage(conv, mine)
    if "voice_status" in data and not access.can_manage(conv, mine):
        state = db.session.get(VoiceState, mine.user_id) if mine else None
        if state is None or state.conversation_id != conv.id:
            refuse(_("Join the channel to set its status."), 403)
        if not permissions.can(mine.user, conv, "set_voice_channel_status"):
            refuse(_("You don't have permission to do that."), 403)
    return settings


def update(conv: Conversation, mine, data: dict) -> None:
    """Every check first, so a refused request changes nothing."""
    settings = _check(conv, mine, data)
    if "bitrate" in data:
        conv.bitrate = bounded_int(data["bitrate"], 8, max_bitrate(), N_("The bitrate"), " kbps")
    if "user_limit" in data:
        conv.user_limit = bounded_int(data["user_limit"], 0, 99, N_("The user limit"))
    if "video_quality" in data:
        if data["video_quality"] not in VIDEO_QUALITIES:
            refuse(_("Choose a video quality from the list."))
        conv.video_quality = data["video_quality"]
    if "voice_status" in data:
        raw = data["voice_status"]
        conv.voice_status = raw.strip()[:MAX_STATUS] if isinstance(raw, str) else ""
    if settings:
        audit.record("channel.voice", "channel", conv.id, name=conv.name)
    db.session.commit()
    channels.conversation_event(conv)
