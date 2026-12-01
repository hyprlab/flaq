"""/api/v1/search: messages, by hashes the server can't reverse.

Messages are end-to-end encrypted (docs/ENCRYPTION.md#search), so the app
does the reading: for each word typed it sends that word's hash under every
epoch the person holds, and a message matches when it has one hash from
every word's group. The server never sees the words. Modifiers (from:, in:,
has:, dates) are about what the server knows anyway and arrive as text
(``searchquery.py`` reads them). Channels and people are matched by the app,
which has them. Results are only ever from conversations the person may read,
whatever hashes are sent.

Each word group is one join on the index's (token, message_id) index, so the
database starts from the rarest word and checks the others by lookup, and
newest-first paging walks the same index backwards. The page is found as
message ids first, then loaded, so the joins never compare whole rows.
"""

import re

from flask import Blueprint, jsonify
from flask_login import current_user, login_required
from sqlalchemy import and_, exists, false, func, or_, select
from sqlalchemy.orm import aliased

from . import events
from .i18n import N_, _
from .models import Conversation, File, Membership, Mention, Message, SearchToken, db
from .searchquery import Query, conversation_id, parse, time_range, user_id
from .serialize import conversation_json, message_json
from .validation import json_body, refuse

bp = Blueprint("search", __name__, url_prefix="/api/v1")

TOKEN_RE = re.compile(r"^[0-9a-f]{16}$")
MAX_GROUPS = 10
MAX_GROUP = 5000
MAX_HASHES = 30000  # every group together, so one search stays one query
PER_PAGE = 30
MAX_PAGE = 100
MALFORMED = N_("That search could not be read.")


def _mine():
    return select(Membership.conversation_id).where(Membership.user_id == current_user.id)


def _readable():
    """Messages the person may read: in anything they're in, or any public channel."""
    public = select(Conversation.id).where(Conversation.kind == "channel")
    return or_(Message.conversation_id.in_(_mine()), Message.conversation_id.in_(public))


def _has_token(tokens) -> exists:
    return exists().where(SearchToken.message_id == Message.id, SearchToken.token.in_(tokens))


def _has_file(kind: str | None = None, embed: bool = False) -> exists:
    found = exists().where(File.message_id == Message.id, File.embed.is_(embed))
    return found.where(File.kind == kind) if kind else found


HAS = {
    "file": lambda hashes: _has_file(),
    "image": lambda hashes: _has_file("image"),
    "video": lambda hashes: _has_file("video"),
    "sound": lambda hashes: _has_file("audio"),
    "audio": lambda hashes: _has_file("audio"),
    # Previews with a picture: the server can't see those without one.
    "embed": lambda hashes: _has_file(embed=True),
    "poll": lambda hashes: Message.poll_answers.isnot(None),
    "pin": lambda hashes: Message.pinned_at.isnot(None),
    # The app hashes "http" and "www" for has:link, like any word; with no
    # hashes (no keys held) nothing can match.
    "link": lambda hashes: _has_token(hashes["link"]) if hashes["link"] else false(),
}


def clean_group(group) -> list[str]:
    """One word's hashes, as the app computed them, each once."""
    if not isinstance(group, list) or len(group) > MAX_GROUP:
        refuse(_(MALFORMED))
    if not all(isinstance(t, str) and TOKEN_RE.match(t) for t in group):
        refuse(_(MALFORMED))
    return sorted(set(group))


def clean_groups(raw) -> list[list[str]]:
    """Lists of hashes, one list a word."""
    if raw is None:
        return []
    if not isinstance(raw, list):
        refuse(_(MALFORMED))
    if len(raw) > MAX_GROUPS:
        refuse(_("Search for at most ten words at a time."))
    return [clean_group(g) for g in raw]


def read_hashes(data: dict) -> dict:
    """{words, exclude, link} from the request. A word with no hashes (the
    person holds no keys it could be under) still counts: nothing matches it."""
    hashes = {
        "words": clean_groups(data.get("words")),
        "exclude": [g for g in clean_groups(data.get("exclude")) if g],
        "link": clean_group(data.get("link") if data.get("link") is not None else []),
    }
    if sum(map(len, hashes["words"] + hashes["exclude"])) + len(hashes["link"]) > MAX_HASHES:
        refuse(_("That search is too long. Search for fewer words."))
    return hashes


def _match_words(query, groups: list[list[str]]):
    for group in groups:
        index = aliased(SearchToken)
        query = query.join(index, and_(index.message_id == Message.id, index.token.in_(group)))
    return query


def _narrow(query, q: Query, tz: str | None, hashes: dict):
    mods = q.mods
    if "from" in mods:
        query = query.where(Message.user_id.in_([user_id(v) for v in mods["from"]]))
    if "mentions" in mods:
        named = [user_id(v) for v in mods["mentions"]]
        query = query.where(exists().where(Mention.message_id == Message.id, Mention.user_id.in_(named)))
    if "in" in mods:
        query = query.where(Message.conversation_id.in_([conversation_id(v) for v in mods["in"]]))
    if "pinned" in mods:
        pinned = mods["pinned"][-1].lower() in ("true", "yes", "1")
        query = query.where(Message.pinned_at.isnot(None) if pinned else Message.pinned_at.is_(None))
    for has in {v.lower().rstrip("s") for v in mods.get("has", [])}:
        if has in HAS:
            query = query.where(HAS[has](hashes))
    start, end = time_range(mods, tz)
    if start:
        query = query.where(Message.created_at >= start)
    if end:
        query = query.where(Message.created_at < end)
    for group in hashes["exclude"]:
        query = query.where(~_has_token(group))
    return query


def messages(q: Query, hashes: dict, page: int, tz: str | None = None, oldest: bool = False):
    """A page of matching messages, newest first (or oldest), whether there
    are more, and how many match in all."""
    words = hashes["words"]
    if (not words and not q.narrowed) or not all(words):
        return [], False, 0
    ids = select(Message.id).where(_readable(), Message.deleted_at.is_(None), Message.kind != "system")
    ids = _narrow(_match_words(ids, words), q, tz, hashes).distinct()
    order = Message.id.asc() if oldest else Message.id.desc()
    found = db.session.scalars(ids.order_by(order).offset(page * PER_PAGE).limit(PER_PAGE + 1)).all()
    total = db.session.scalar(select(func.count()).select_from(ids.subquery()))
    rows = Message.query.filter(Message.id.in_(found[:PER_PAGE])).order_by(order).all()
    return rows, len(found) > PER_PAGE, total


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


@bp.post("/search")
@login_required
def search():
    """{q: the modifiers, words: [[hashes of a word], ...], exclude: [[...]],
    link: [hashes of "http" and "www"], page, tz, sort: "newest" or "oldest"}."""
    data = json_body()
    q = parse(data.get("q") if isinstance(data.get("q"), str) else "")
    hashes = read_hashes(data)
    page = data.get("page") if isinstance(data.get("page"), int) else 0
    page = min(MAX_PAGE, max(0, page))
    tz = data.get("tz") if isinstance(data.get("tz"), str) else None
    rows, more, total = messages(q, hashes, page, tz, data.get("sort") == "oldest")
    convs = Conversation.query.filter(Conversation.id.in_({m.conversation_id for m in rows}))
    found = [message_json(m) for m in rows]
    return jsonify(messages=found, more=more, page=page, total=total, conversations=_json(convs))
