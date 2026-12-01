"""Friends, friend requests and blocks, as Discord has them, and the notes
someone keeps about another person.

Each person's rows say how they stand toward someone; a change is told to
both, each seeing their own side ("relationship.changed"). Blocking someone
ends a friendship and any request, and stops new direct messages and
messages in an existing one either way (channels.open_direct,
messaging.post). A note arrives sealed by the writer's app and is only kept
here (docs/ENCRYPTION.md#notes).
"""

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import events
from .i18n import _
from .models import Note, Relationship, User, db
from .models.base import iso
from .validation import json_body, refuse

bp = Blueprint("friends", __name__, url_prefix="/api/v1")

MAX_NOTE = 2000  # sealed, base64: a note of a few hundred characters


def kind_of(user_id: int, other_id: int) -> str | None:
    row = Relationship.query.filter_by(user_id=user_id, other_id=other_id).first()
    return row.kind if row else None


def blocked_between(a: int, b: int) -> bool:
    """Either has blocked the other."""
    return (
        Relationship.query.filter(
            Relationship.kind == "blocked",
            ((Relationship.user_id == a) & (Relationship.other_id == b))
            | ((Relationship.user_id == b) & (Relationship.other_id == a)),
        ).first()
        is not None
    )


def check_not_blocked(conv, author_id: int) -> None:
    """A direct message between two people where one blocked the other is closed."""
    if conv.kind != "dm":
        return
    other = next((uid for uid in events.member_ids(conv.id) if uid != author_id), None)
    if other is not None and blocked_between(author_id, other):
        refuse(_("Your message could not be delivered. One of you has blocked the other."), 403)


def _json(row: Relationship) -> dict:
    return {"user_id": row.other_id, "type": row.kind, "since": iso(row.created_at)}


def _set(user_id: int, other_id: int, kind: str | None) -> None:
    """user_id's row toward other_id becomes kind, or goes."""
    row = Relationship.query.filter_by(user_id=user_id, other_id=other_id).first()
    if kind is None:
        if row is not None:
            db.session.delete(row)
        return
    if row is None:
        db.session.add(Relationship(user_id=user_id, other_id=other_id, kind=kind))
    elif row.kind != kind:
        row.kind = kind


def _tell(a: int, b: int) -> None:
    """Each of the two, their own side toward the other."""
    for me, them in ((a, b), (b, a)):
        event = {"type": "relationship.changed", "user_id": them, "relationship": kind_of(me, them)}
        events.to_user(me, event)


def _other(user_id: int) -> User:
    other = db.session.get(User, user_id)
    if other is None or not other.is_active or other.id == current_user.id:
        refuse(_("That person is not on this server."), 404)
    return other


def befriend(other: User) -> str:
    """A request, or accepting theirs; what you now are to them."""
    me = current_user.id
    theirs = kind_of(other.id, me)
    if blocked_between(me, other.id) or (theirs != "outgoing" and not other.allow_friend_requests):
        refuse(_("You can't send this person a friend request."), 403)
    if theirs in ("outgoing", "friend"):
        _set(me, other.id, "friend")
        _set(other.id, me, "friend")
    elif kind_of(me, other.id) != "friend":
        _set(me, other.id, "outgoing")
        _set(other.id, me, "incoming")
    return kind_of(me, other.id) or "outgoing"


def block(other: User) -> None:
    me = current_user.id
    _set(me, other.id, "blocked")
    if kind_of(other.id, me) != "blocked":
        _set(other.id, me, None)


@bp.get("/relationships")
@login_required
def listed():
    rows = Relationship.query.filter_by(user_id=current_user.id).order_by(Relationship.id)
    return jsonify(relationships=[_json(r) for r in rows])


@bp.post("/relationships")
@login_required
def by_handle():
    """{handle}: a friend request to the person with that username."""
    handle = str(json_body().get("handle") or "").strip().lstrip("@").lower()
    other = User.query.filter_by(handle=handle, is_active=True).first() if handle else None
    if other is None or other.id == current_user.id:
        refuse(_("No one here has that username. Check its spelling."), 404)
    befriend(other)
    db.session.commit()
    _tell(current_user.id, other.id)
    return jsonify(
        relationship=_json(Relationship.query.filter_by(user_id=current_user.id, other_id=other.id).one())
    )


@bp.put("/relationships/<int:user_id>")
@login_required
def change(user_id):
    """{type}: "friend" asks (or accepts their request), "blocked" blocks."""
    other = _other(user_id)
    wanted = json_body().get("type")
    if wanted == "friend":
        befriend(other)
    elif wanted == "blocked":
        block(other)
    else:
        refuse(_("Choose friend or blocked."))
    db.session.commit()
    _tell(current_user.id, other.id)
    return jsonify(
        relationship=_json(Relationship.query.filter_by(user_id=current_user.id, other_id=user_id).one())
    )


@bp.delete("/relationships/<int:user_id>")
@login_required
def end(user_id):
    """Unfriend, cancel or turn down a request, or unblock."""
    me = current_user.id
    mine = kind_of(me, user_id)
    _set(me, user_id, None)
    if mine in ("friend", "outgoing", "incoming") and kind_of(user_id, me) != "blocked":
        _set(user_id, me, None)
    db.session.commit()
    _tell(me, user_id)
    return jsonify(ok=True)


@bp.get("/notes")
@login_required
def notes():
    rows = Note.query.filter_by(user_id=current_user.id)
    return jsonify(notes={str(n.about_id): n.sealed for n in rows})


@bp.put("/notes/<int:user_id>")
@login_required
def set_note(user_id):
    """{note}: sealed by the app; empty removes it."""
    _other(user_id)
    sealed = json_body().get("note") or ""
    if not isinstance(sealed, str) or len(sealed) > MAX_NOTE:
        refuse(_("That note is too long."))
    row = Note.query.filter_by(user_id=current_user.id, about_id=user_id).first()
    if not sealed:
        if row is not None:
            db.session.delete(row)
    elif row is None:
        db.session.add(Note(user_id=current_user.id, about_id=user_id, sealed=sealed))
    else:
        row.sealed = sealed
    db.session.commit()
    events.to_user(current_user.id, {"type": "note.changed", "user_id": user_id, "note": sealed or None})
    return jsonify(ok=True)


@bp.get("/users/<int:user_id>/mutual")
@login_required
def mutual(user_id):
    """{friend_ids}: the friends you and they share."""
    _other(user_id)
    mine = {r.other_id for r in Relationship.query.filter_by(user_id=current_user.id, kind="friend")}
    theirs = {r.other_id for r in Relationship.query.filter_by(user_id=user_id, kind="friend")}
    return jsonify(friend_ids=sorted(mine & theirs))
