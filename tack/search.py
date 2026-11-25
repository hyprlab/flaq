"""/api/v1/search: messages, channels and people.

Message text is encrypted, so words are matched through the blind index
(``crypto.Keyring.index_tokens``): each word typed must match a word, or the
start of a word, in the message or its files' names. Modifiers narrow it, as
in Slack (``searchquery.py`` reads them). Results are only ever from
conversations the person may read: the ones they are in, and public channels.

Each word is one join on the index's (token, message_id) index, so the
database starts from the rarest word and checks the others by lookup, and
newest-first paging walks the same index backwards. Nothing about the
person's conversations is loaded into Python first.
"""

from flask import Blueprint, jsonify, request
from flask_login import current_user, login_required
from sqlalchemy import and_, case, exists, func, or_, select
from sqlalchemy.orm import aliased

from . import events
from .crypto import keyring, words
from .models import Conversation, File, Membership, Message, SearchToken, User
from .searchquery import Query, conversation_id, parse, time_range, user_id
from .serialize import conversation_json, message_json, user_json

bp = Blueprint("search", __name__, url_prefix="/api/v1")

PER_PAGE = 30
MAX_PAGE = 100
OTHERS = 8


def _mine():
    return select(Membership.conversation_id).where(Membership.user_id == current_user.id)


def _readable():
    """Messages the person may read: in anything they're in, or any public channel."""
    public = select(Conversation.id).where(Conversation.kind == "channel")
    return or_(Message.conversation_id.in_(_mine()), Message.conversation_id.in_(public))


def _has_token(tokens) -> exists:
    return exists().where(SearchToken.message_id == Message.id, SearchToken.token.in_(tokens))


def _has_file(kind: str | None = None) -> exists:
    found = exists().where(File.message_id == Message.id)
    return found.where(File.kind == kind) if kind else found


HAS = {
    "file": lambda: _has_file(),
    "image": lambda: _has_file("image"),
    "pin": lambda: Message.pinned_at.isnot(None),
    "link": lambda: _has_token(keyring().query_tokens("http www")),
}


def _match_words(query, text: str):
    for token in keyring().query_tokens(text):
        index = aliased(SearchToken)
        query = query.join(index, and_(index.message_id == Message.id, index.token == token))
    return query


def _narrow(query, q: Query, tz: str | None):
    mods = q.mods
    if "from" in mods:
        query = query.filter(Message.user_id.in_([user_id(v) for v in mods["from"]]))
    if "in" in mods:
        query = query.filter(Message.conversation_id.in_([conversation_id(v) for v in mods["in"]]))
    for has in {v.lower() for v in mods.get("has", [])}:
        if has.rstrip("s") in HAS:
            query = query.filter(HAS[has.rstrip("s")]())
    start, end = time_range(mods, tz)
    if start:
        query = query.filter(Message.created_at >= start)
    if end:
        query = query.filter(Message.created_at < end)
    if keyring().query_tokens(q.exclude):
        query = query.filter(~_has_token(keyring().query_tokens(q.exclude)))
    return query


def searchable(q: Query) -> bool:
    """Whether the query asks for anything: a word long enough to match, or a modifier."""
    return bool(keyring().query_tokens(q.text)) or (q.narrowed and not words(q.text))


def messages(q: Query, page: int, tz: str | None = None) -> tuple[list[Message], bool]:
    """A page of matching messages, newest first, and whether there are more."""
    if not searchable(q):
        return [], False
    query = Message.query.filter(_readable(), Message.deleted_at.is_(None), Message.kind != "system")
    query = _narrow(_match_words(query, q.text), q, tz)
    rows = query.order_by(Message.id.desc()).offset(page * PER_PAGE).limit(PER_PAGE + 1).all()
    return rows[:PER_PAGE], len(rows) > PER_PAGE


def _like(text: str) -> str:
    term = text.strip().lower().lstrip("#@")
    return "%" + term.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_") + "%"


def _channels(text: str) -> list[Conversation]:
    """Public channels, and private ones the person is in, whose name has the text."""
    like, starts = _like(text), _like(text)[1:]
    visible = or_(
        Conversation.kind == "channel", and_(Conversation.kind == "private", Conversation.id.in_(_mine()))
    )
    return (
        Conversation.query.filter(visible, Conversation.name.like(like, escape="\\"))
        .order_by(
            Conversation.archived_at.isnot(None),
            case((Conversation.name.like(starts, escape="\\"), 0), else_=1),
        )
        .order_by(Conversation.name)
        .limit(OTHERS)
        .all()
    )


def _people(text: str) -> list[User]:
    like = _like(text)
    return (
        User.query.filter(User.is_active.is_(True))
        .filter(or_(func.lower(User.name).like(like, escape="\\"), User.handle.like(like, escape="\\")))
        .order_by(func.lower(func.coalesce(User.name, User.handle)))
        .limit(OTHERS)
        .all()
    )


def _json(convs) -> list[dict]:
    """Conversations with the person's membership, and who is in each direct
    message (to name it)."""
    ids = [c.id for c in convs]
    mine = {
        m.conversation_id: m
        for m in Membership.query.filter(Membership.conversation_id.in_(ids)).filter_by(
            user_id=current_user.id
        )
    }
    return [
        conversation_json(c, mine.get(c.id), events.member_ids(c.id) if c.is_direct else None) for c in convs
    ]


@bp.get("/search")
@login_required
def search():
    q = parse((request.args.get("q") or "").strip())
    page = min(MAX_PAGE, max(0, request.args.get("page", 0, type=int)))
    rows, more = messages(q, page, request.args.get("tz"))
    show_others = page == 0 and not q.narrowed and bool(words(q.text))
    chans = _channels(q.text) if show_others else []
    return jsonify(
        messages=[message_json(m) for m in rows],
        more=more,
        page=page,
        terms=words(q.text),
        conversations=_json(
            Conversation.query.filter(Conversation.id.in_({m.conversation_id for m in rows}))
        ),
        channels=_json(chans),
        users=[user_json(u) for u in (_people(q.text) if show_others else [])],
    )
