"""A person's status, away flag and notification pause: set from the
profile, from slash commands, and expired by the worker. Every change is
published to everyone, since anyone may see the person."""

import re
from datetime import timedelta

from flask_login import current_user

from . import events
from .i18n import _, ngettext
from .models import User, db, utcnow
from .serialize import user_json
from .validation import refuse

# ":name:" or an emoji character (with its modifiers); a word is status text.
EMOJI_RE = re.compile(r"^(:[\w+-]+:|[^\w\s]\S{0,7})(?:\s+(.*))?$", re.S)
MAX_STATUS = 100
MAX_DND_MINUTES = 7 * 24 * 60


def publish_user(user: User) -> None:
    events.publish(None, {"type": "user.updated", "user": user_json(user)})


def _me() -> User:
    return current_user._get_current_object()


def set_status(emoji: str, text: str, minutes: int | None = None) -> User:
    user = _me()
    user.status_emoji = (emoji or "")[:64]
    user.status_text = (text or "").strip()[:MAX_STATUS]
    user.status_expires_at = utcnow() + timedelta(minutes=minutes) if minutes else None
    db.session.commit()
    publish_user(user)
    return user


def from_command(rest: str) -> dict:
    if not rest:
        set_status("", "")
        return {"ok": True, "command": "status", "notice": _("Status cleared.")}
    match = EMOJI_RE.match(rest)
    emoji, text = (match.group(1), match.group(2) or "") if match else ("💬", rest)
    set_status(emoji, text)
    return {"ok": True, "command": "status", "notice": _("Status set.")}


PRESENCES = ("online", "idle", "dnd", "invisible")


def set_presence(presence: str) -> User:
    """What others see you as; idle is also "set away", as before."""
    if presence not in PRESENCES:
        refuse(_("Choose online, idle, do not disturb or invisible."))
    user = _me()
    user.presence, user.away = presence, presence == "idle"
    db.session.commit()
    publish_user(user)
    from .realtime import announce

    announce(user.id)
    return user


def set_away(away: bool) -> User:
    return set_presence("idle" if away else "online")


def toggle_away() -> dict:
    user = set_away(not _me().away)
    return {
        "ok": True,
        "command": "away",
        "notice": _("You are set away.") if user.away else _("You are active."),
    }


def set_dnd(minutes: int | None) -> User:
    user = _me()
    if minutes is not None and not 0 <= minutes <= MAX_DND_MINUTES:
        refuse(_("Notifications can be paused for up to a week."))
    user.dnd_until = utcnow() + timedelta(minutes=minutes) if minutes else None
    db.session.commit()
    publish_user(user)
    return user


def dnd_command(rest: str) -> dict:
    if not rest:
        on = _me().dnd_until is not None and _me().dnd_until > utcnow()
        set_dnd(None if on else 60)
        return {
            "ok": True,
            "command": "dnd",
            "notice": _("Notifications resumed.") if on else _("Paused for an hour."),
        }
    try:
        minutes = int(rest.split()[0].rstrip("m"))
    except ValueError:
        refuse(_("Say for how many minutes: /dnd 30"))
    set_dnd(minutes)
    paused = ngettext("Paused for %(n)s minute.", "Paused for %(n)s minutes.", minutes) % {"n": minutes}
    return {"ok": True, "command": "dnd", "notice": paused}


def expire_statuses() -> int:
    """For the worker: clear statuses whose time is up, and tell everyone."""
    due = User.query.filter(User.status_expires_at.isnot(None), User.status_expires_at <= utcnow()).all()
    for user in due:
        user.status_emoji, user.status_text, user.status_expires_at = "", "", None
    db.session.commit()
    for user in due:
        publish_user(user)
    return len(due)
