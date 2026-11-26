"""/api/v1 views across conversations: saved messages, followed threads,
and activity (mentions of you, reactions to you)."""

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import unreads
from .models import Membership, Mention, Message, Reaction, SavedItem, ThreadFollow, db
from .models.base import iso
from .serialize import message_json

bp = Blueprint("lists", __name__, url_prefix="/api/v1")

LIMIT = 50


def _my_conversation_ids() -> set[int]:
    return {cid for (cid,) in db.session.query(Membership.conversation_id).filter_by(user_id=current_user.id)}


@bp.get("/saved")
@login_required
def saved():
    rows = (
        db.session.query(SavedItem, Message)
        .join(Message, Message.id == SavedItem.message_id)
        .filter(SavedItem.user_id == current_user.id, Message.deleted_at.is_(None))
        .order_by(SavedItem.created_at.desc())
        .limit(200)
        .all()
    )
    return jsonify(items=[{"saved_at": iso(s.created_at), "message": message_json(m)} for s, m in rows])


@bp.get("/threads")
@login_required
def threads():
    mine = _my_conversation_ids()
    rows = (
        db.session.query(ThreadFollow, Message)
        .join(Message, Message.id == ThreadFollow.thread_id)
        .filter(ThreadFollow.user_id == current_user.id, ThreadFollow.following.is_(True))
        .filter(Message.reply_count > 0, Message.conversation_id.in_(mine))
        .order_by(Message.last_reply_at.desc())
        .limit(LIMIT)
        .all()
    )
    counts = unreads.thread_unreads(current_user.id)
    out = []
    for follow, root in rows:
        latest = (
            Message.query.filter(Message.thread_id == root.id, Message.deleted_at.is_(None))
            .order_by(Message.id.desc())
            .limit(3)
            .all()
        )
        out.append(
            {
                "root": message_json(root),
                "replies": [message_json(m) for m in reversed(latest)],
                "unread": counts.get(root.id, 0),
                "last_read_id": follow.last_read_id,
            }
        )
    return jsonify(threads=out)


@bp.get("/activity")
@login_required
def activity():
    mine = _my_conversation_ids()
    mentions = (
        db.session.query(Message)
        .join(Mention, Mention.message_id == Message.id)
        .filter(Mention.user_id == current_user.id, Message.deleted_at.is_(None))
        .filter(Message.conversation_id.in_(mine))
        .order_by(Message.id.desc())
        .limit(LIMIT)
        .all()
    )
    reactions = (
        db.session.query(Reaction, Message)
        .join(Message, Message.id == Reaction.message_id)
        .filter(Message.user_id == current_user.id, Reaction.user_id != current_user.id)
        .filter(Message.deleted_at.is_(None), Message.conversation_id.in_(mine))
        .order_by(Reaction.id.desc())
        .limit(LIMIT)
        .all()
    )
    items = [{"kind": "mention", "at": iso(m.created_at), "message": message_json(m)} for m in mentions]
    items += [
        {
            "kind": "reaction",
            "at": iso(r.created_at),
            "emoji": r.emoji,
            "user_id": r.user_id,
            "message": message_json(m),
        }
        for r, m in reactions
    ]
    items.sort(key=lambda i: i["at"], reverse=True)
    return jsonify(items=items[:LIMIT])
