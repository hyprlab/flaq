"""Reading a search's modifiers, which narrow it by what the server knows.

The words of a search never arrive here: the app sends their hashes instead
(search.py). What arrives as text are Discord's filters: ``from:@ana`` (or
``from:me``), ``mentions:@ana`` (by name or through @here and @channel),
``in:#general``, ``in:@ana`` (the direct message with Ana), ``in:@ana,@bo``
(the group message with both), ``has:`` ``link``, ``embed``, ``file``,
``image``, ``video``, ``sound``, ``poll`` or ``pin``, ``pinned:true`` or
``false``, and ``before:``, ``after:``, ``during:`` (or ``on:``) with a
``YYYY-MM-DD`` date, ``today`` or ``yesterday``. Days are the searcher's own, in their time zone. Modifiers of
the same kind are alternatives (``from:@a from:@b`` is either); different
kinds all apply. Anything else in the text is ignored.
"""

from dataclasses import dataclass, field
from datetime import date, datetime, timedelta
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from flask_login import current_user

from .models import Conversation, User, db

NAMES = ("from", "mentions", "in", "has", "pinned", "before", "after", "during", "on")
MAX_MODS = 20


@dataclass
class Query:
    mods: dict = field(default_factory=dict)

    @property
    def narrowed(self) -> bool:
        return bool(self.mods)


def parse(q: str) -> Query:
    """The modifiers in q, by name, at most twenty of them."""
    mods: dict[str, list[str]] = {}
    for part in q[:2000].split()[:MAX_MODS]:
        name, sep, value = part.partition(":")
        name = name.lower()
        if sep and name in NAMES and value.strip("@#<>,"):
            mods.setdefault(name, []).append(value)
    return Query(mods)


def _handle(value: str) -> str:
    return value.strip().lstrip("<").lstrip("@").rstrip(">").lower()


def user_id(value: str) -> int:
    """A person by @handle, ``me``, or ``<@id>``; -1 when there is no such person."""
    v = _handle(value)
    if v == "me":
        return current_user.id
    user = db.session.get(User, int(v)) if v.isdigit() else User.query.filter_by(handle=v).first()
    return user.id if user else -1


def _direct(handles: list[str]) -> Conversation | None:
    ids = {user_id(h) for h in handles if h}
    if -1 in ids:
        return None
    key = ":".join(str(i) for i in sorted(ids | {current_user.id}))
    return Conversation.query.filter_by(dm_key=key).first()


def _channel(name: str) -> Conversation | None:
    return Conversation.query.filter(
        Conversation.kind.in_(("channel", "private")), Conversation.name == name.lstrip("#").lower()
    ).first()


def conversation_id(value: str) -> int:
    """``#name``, ``@handle``, ``@a,@b``, or a bare name (a channel first,
    then a person); -1 when nothing by that name can be found."""
    value = value.strip().rstrip(",")
    if value.startswith("@"):
        conv = _direct(value.split(","))
    elif value.startswith("#"):
        conv = _channel(value)
    else:
        conv = _channel(value) or _direct([value])
    return conv.id if conv else -1


def _zone(name: str | None) -> ZoneInfo:
    for candidate in (name, getattr(current_user, "timezone", ""), "UTC"):
        try:
            return ZoneInfo(candidate)
        except (ZoneInfoNotFoundError, ValueError, TypeError):
            continue
    return ZoneInfo("UTC")


def _date(value: str, zone: ZoneInfo) -> date | None:
    today = datetime.now(zone).date()
    words = {"today": today, "yesterday": today - timedelta(days=1)}
    if value.lower() in words:
        return words[value.lower()]
    try:
        return date.fromisoformat(value)
    except ValueError:
        return None


def _midnight(day: date, zone: ZoneInfo) -> datetime:
    """The start of a day where the searcher is, as naive UTC (how times are stored)."""
    local = datetime(day.year, day.month, day.day, tzinfo=zone)
    return local.astimezone(ZoneInfo("UTC")).replace(tzinfo=None)


def time_range(mods: dict, tz: str | None = None) -> tuple[datetime | None, datetime | None]:
    """From (inclusive) and until (exclusive) as stored times; None for open ends.
    ``before:`` and ``after:`` leave out the day they name, as in Slack."""
    zone = _zone(tz)
    start = end = None
    days = {name: _date((mods.get(name) or [""])[-1], zone) for name in ("before", "after", "on")}
    days["on"] = days["on"] or _date((mods.get("during") or [""])[-1], zone)
    if days["on"]:
        start, end = _midnight(days["on"], zone), _midnight(days["on"] + timedelta(days=1), zone)
    if days["after"]:
        after = _midnight(days["after"] + timedelta(days=1), zone)
        start = max(start, after) if start else after
    if days["before"]:
        before = _midnight(days["before"], zone)
        end = min(end, before) if end else before
    return start, end
