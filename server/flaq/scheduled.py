"""Scheduled events, as Discord's (docs/API.md#events): a title, when, where
(a channel here, or a place in words), and a description, with who is
interested. Anyone with Manage Server, or Create Invite as Discord's
Create Events stands in, makes them; whoever made one may change or cancel
it. The worker tells the interested when one starts (event.started).
Titles and descriptions are seen by the server, like a channel's topic.
"""

from datetime import UTC, datetime, timedelta

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import audit, events, permissions
from .i18n import _
from .models import Conversation, EventInterest, ScheduledEvent, db, utcnow
from .models.base import iso
from .validation import json_body, refuse

bp = Blueprint("scheduled", __name__, url_prefix="/api/v1")


def event_json(e: ScheduledEvent) -> dict:
    ids = [uid for (uid,) in db.session.query(EventInterest.user_id).filter_by(event_id=e.id)]
    return {
        "id": e.id,
        "title": e.title,
        "description": e.description,
        "starts_at": iso(e.starts_at),
        "ends_at": iso(e.ends_at),
        "channel_id": e.channel_id,
        "location": e.location,
        "created_by": e.created_by,
        "interested": len(ids),
        "me_interested": current_user.id in ids,
    }


def _when(raw, problem: str) -> datetime:
    try:
        parsed = datetime.fromisoformat(str(raw).replace("Z", "+00:00"))
    except (TypeError, ValueError):
        refuse(problem)
    return parsed.astimezone(UTC).replace(tzinfo=None) if parsed.tzinfo else parsed


def _apply(e: ScheduledEvent, data: dict) -> None:
    if "title" in data:
        e.title = str(data.get("title") or "").strip()[:100]
        if not e.title:
            refuse(_("Give the event a title."))
    if "description" in data:
        e.description = str(data.get("description") or "").strip()[:1000]
    if "starts_at" in data:
        e.starts_at = _when(data["starts_at"], _("Choose when it starts."))
    if "ends_at" in data:
        e.ends_at = _when(data["ends_at"], _("Choose when it ends.")) if data["ends_at"] else None
    if e.ends_at and e.ends_at <= e.starts_at:
        refuse(_("It has to end after it starts."))
    if "channel_id" in data:
        conv = db.session.get(Conversation, data["channel_id"]) if type(data["channel_id"]) is int else None
        e.channel_id = conv.id if conv is not None and conv.is_channel else None
    if "location" in data:
        e.location = str(data.get("location") or "").strip()[:100]


def _maker() -> None:
    if not (
        permissions.can(current_user, None, "manage_server")
        or permissions.can(current_user, None, "create_invite")
    ):
        refuse(_("You can't make events here."), 403)


def _own(event_id: int) -> ScheduledEvent:
    e = db.get_or_404(ScheduledEvent, event_id)
    if e.created_by != current_user.id and not permissions.can(current_user, None, "manage_server"):
        refuse(_("Only whoever made the event, or someone with Manage Server, can change it."), 403)
    return e


def _changed(e: ScheduledEvent | None, event_id: int) -> None:
    db.session.commit()
    events.publish(None, {"type": "event.changed", "event_id": event_id})


@bp.get("/events")
@login_required
def listing():
    """Events not over, soonest first; one with no end is over 6 hours in."""
    now = utcnow()
    rows = ScheduledEvent.query.filter(
        (ScheduledEvent.ends_at > now)
        | (ScheduledEvent.ends_at.is_(None) & (ScheduledEvent.starts_at > now - timedelta(hours=6)))
    )
    return jsonify(events=[event_json(e) for e in rows.order_by(ScheduledEvent.starts_at)])


@bp.post("/events")
@login_required
def create():
    """{title, description, starts_at, ends_at, channel_id, location}."""
    _maker()
    data = json_body()
    for needed in ("title", "starts_at"):
        data.setdefault(needed, "")
    e = ScheduledEvent(title="", starts_at=utcnow(), created_by=current_user.id)
    _apply(e, data)
    if e.starts_at < utcnow():
        refuse(_("Choose a time that hasn't passed."))
    db.session.add(e)
    db.session.flush()
    db.session.add(EventInterest(event_id=e.id, user_id=current_user.id))
    audit.record("event.create", "event", e.id, title=e.title)
    _changed(e, e.id)
    return jsonify(event=event_json(e)), 201


@bp.patch("/events/<int:event_id>")
@login_required
def change(event_id):
    e = _own(event_id)
    _apply(e, json_body())
    audit.record("event.update", "event", e.id, title=e.title)
    _changed(e, e.id)
    return jsonify(event=event_json(e))


@bp.delete("/events/<int:event_id>")
@login_required
def cancel(event_id):
    e = _own(event_id)
    audit.record("event.delete", "event", e.id, title=e.title)
    db.session.delete(e)
    _changed(None, event_id)
    return jsonify(ok=True)


@bp.route("/events/<int:event_id>/interested", methods=["PUT", "DELETE"])
@login_required
def interested(event_id):
    from flask import request

    db.get_or_404(ScheduledEvent, event_id)
    row = db.session.get(EventInterest, (event_id, current_user.id))
    if request.method == "PUT" and row is None:
        db.session.add(EventInterest(event_id=event_id, user_id=current_user.id))
    elif request.method == "DELETE" and row is not None:
        db.session.delete(row)
    _changed(None, event_id)
    return jsonify(ok=True)


def start_due() -> int:
    """For the worker: events whose time came, told to the interested once."""
    due = ScheduledEvent.query.filter(
        ScheduledEvent.started.is_(False), ScheduledEvent.starts_at <= utcnow()
    ).all()
    for e in due:
        e.started = True
    db.session.commit()
    for e in due:
        ids = [uid for (uid,) in db.session.query(EventInterest.user_id).filter_by(event_id=e.id)]
        events.publish(ids, {"type": "event.started", "event_id": e.id, "title": e.title})
    return len(due)
