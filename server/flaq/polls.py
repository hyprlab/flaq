"""Polls, as Discord has them. The question and its answers are sealed in
the message's cipher; beside it the app declares how many answers there are,
whether several may be chosen, and for how long it runs. The server keeps
the votes as answer numbers, which every member sees, as Discord shows who
voted for what, and stops taking them when the poll ends.
"""

from datetime import timedelta

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import access, messaging, permissions
from .i18n import _
from .models import Conversation, Message, PollVote, db, utcnow
from .models.base import iso
from .validation import json_body, refuse

bp = Blueprint("polls", __name__, url_prefix="/api/v1")

MAX_ANSWERS = 10
# Discord's choices: an hour, four, eight, a day, three days, a week.
HOURS = (1, 4, 8, 24, 72, 168)


def start(msg: Message, raw) -> None:
    """A new message's poll, as its app declared it: {answers, multi, hours}."""
    if raw is None:
        return
    if not isinstance(raw, dict):
        refuse(_("That poll could not be read."))
    answers, hours = raw.get("answers"), raw.get("hours", 24)
    if type(answers) is not int or not 1 <= answers <= MAX_ANSWERS:
        refuse(_("A poll has from 1 to %(n)d answers.") % {"n": MAX_ANSWERS})
    if hours not in HOURS:
        refuse(_("A poll runs for an hour, 4 or 8 hours, a day, 3 days or a week."))
    msg.poll_answers, msg.poll_multi = answers, bool(raw.get("multi"))
    msg.poll_ends_at = utcnow() + timedelta(hours=hours)


def poll_json(m: Message) -> dict | None:
    if m.poll_answers is None:
        return None
    votes = PollVote.query.filter_by(message_id=m.id).order_by(PollVote.id).all()
    return {
        "answers": m.poll_answers,
        "multi": m.poll_multi,
        "ends_at": iso(m.poll_ends_at),
        "ended": m.poll_ends_at is not None and m.poll_ends_at <= utcnow(),
        "votes": [{"user_id": v.user_id, "answer": v.answer} for v in votes],
    }


def _poll(msg_id: int) -> Message:
    msg, conv, _mine = access.visible_message(msg_id)
    access.member_conversation(conv.id)
    if msg.poll_answers is None or msg.deleted_at is not None:
        refuse(_("That message has no poll."), 404)
    return msg


@bp.put("/messages/<int:msg_id>/votes")
@login_required
def vote(msg_id):
    """{answers: [numbers]}: your choice, replacing any before; [] takes it back."""
    msg = _poll(msg_id)
    if msg.poll_ends_at <= utcnow():
        refuse(_("This poll has ended."), 403)
    chosen = json_body().get("answers")
    if not isinstance(chosen, list) or not all(type(a) is int and 0 <= a < msg.poll_answers for a in chosen):
        refuse(_("Choose one of the poll's answers."))
    if len(set(chosen)) > 1 and not msg.poll_multi:
        refuse(_("This poll takes one answer."))
    PollVote.query.filter_by(message_id=msg.id, user_id=current_user.id).delete()
    for answer in sorted(set(chosen)):
        db.session.add(PollVote(message_id=msg.id, user_id=current_user.id, answer=answer))
    db.session.commit()
    messaging.updated(msg)
    return jsonify(ok=True)


@bp.post("/messages/<int:msg_id>/poll/end")
@login_required
def end(msg_id):
    """Ends the poll now: its author, or Manage Messages."""
    msg = _poll(msg_id)
    conv = db.session.get(Conversation, msg.conversation_id)
    if msg.user_id != current_user.id and not permissions.can(current_user, conv, "manage_messages"):
        refuse(_("Only whoever made the poll can end it."), 403)
    if msg.poll_ends_at > utcnow():
        msg.poll_ends_at = utcnow()
        db.session.commit()
        messaging.updated(msg)
    return jsonify(ok=True)
