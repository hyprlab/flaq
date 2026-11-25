"""Posting, editing and deleting messages, and what each one sets off.

Routes and the slash commands call these; they check what only the message
can tell (who wrote it, whether a thread exists), change the database,
commit, and then publish. Who may act in the conversation at all is
``access.py``'s to decide, before these are called.
"""

from flask_login import current_user

from . import events, notify, storage, textparse
from .crypto import keyring
from .models import (
    Conversation,
    File,
    Membership,
    Mention,
    Message,
    SearchToken,
    ThreadFollow,
    db,
    utcnow,
)
from .serialize import message_json
from .validation import refuse

MAX_FILES = 10


def _text(raw, allow_empty: bool = False) -> str:
    text = textparse.normalize(raw if isinstance(raw, str) else "")
    if len(text) > textparse.MAX_TEXT:
        refuse(f"Messages are limited to {textparse.MAX_TEXT:,} characters.")
    if not text and not allow_empty:
        refuse("Write something first.")
    return text


def _ids(raw: list, problem: str, status: int = 400) -> list[int]:
    """Ids a client sent, which may be anything: integers, or a refusal."""
    try:
        return [int(i) for i in raw]
    except (TypeError, ValueError):
        refuse(problem, status)


def _thread_root(conv: Conversation, thread_id) -> Message | None:
    if not thread_id:
        return None
    (root_id,) = _ids([thread_id], "That thread is not in this conversation.", 404)
    root = db.session.get(Message, root_id)
    if root is None or root.conversation_id != conv.id or root.thread_id is not None:
        refuse("That thread is not in this conversation.", 404)
    if root.kind == "system":
        refuse("System messages can't be replied to.")
    return root


def _attach(msg: Message, conv: Conversation, file_ids) -> list[File]:
    ids = _ids(file_ids or [], "One of the files is gone. Upload it again.")[:MAX_FILES]
    if not ids:
        return []
    files = File.query.filter(File.id.in_(ids), File.user_id == msg.user_id, File.message_id.is_(None)).all()
    if len(files) != len(set(ids)):
        refuse("One of the files is gone. Upload it again.")
    for f in files:
        f.message_id, f.conversation_id = msg.id, conv.id
    return files


def index(msg: Message, files=()) -> None:
    """Replace the message's blind-index entries with ones for its text now."""
    SearchToken.query.filter_by(message_id=msg.id).delete()
    text = " ".join([msg.text or ""] + [f.name for f in files])
    for token in keyring().index_tokens(text):
        db.session.add(SearchToken(message_id=msg.id, conversation_id=msg.conversation_id, token=token))


def _mentions(msg: Message, conv: Conversation) -> set[int]:
    """Record who the message calls on. Direct messages call on everyone in
    them by being sent, so they need no rows."""
    if conv.is_direct or msg.kind == "system":
        return set()
    members = set(events.member_ids(conv.id))
    named = textparse.mentioned_users(msg.text) & members
    calls = textparse.specials(msg.text)
    if "channel" in calls:
        named |= members
    elif "here" in calls:
        from .realtime import presence_map

        named |= members & set(presence_map()["active"])
    named.discard(msg.user_id)
    known = {uid for (uid,) in db.session.query(Mention.user_id).filter_by(message_id=msg.id)}
    for uid in named - known:
        db.session.add(Mention(message_id=msg.id, user_id=uid, conversation_id=conv.id))
    if known - named:  # an edit that no longer names them
        Mention.query.filter(Mention.message_id == msg.id, Mention.user_id.in_(known - named)).delete()
    return named


def follow(user_id: int, root: Message, read_to: int = 0) -> None:
    row = ThreadFollow.query.filter_by(user_id=user_id, thread_id=root.id).first()
    if row is None:
        db.session.add(ThreadFollow(user_id=user_id, thread_id=root.id, last_read_id=read_to))
    elif read_to > row.last_read_id:
        row.last_read_id = read_to


def _after_reply(msg: Message, root: Message, mentioned: set[int]) -> None:
    root.note_reply(msg.user_id, msg.created_at)
    follow(msg.user_id, root, msg.id)
    if root.user_id:
        follow(root.user_id, root)
    for uid in mentioned:
        follow(uid, root)


def _touch_conversation(conv: Conversation, msg: Message, author: Membership) -> None:
    if msg.thread_id is None or msg.broadcast:
        conv.last_message_id, conv.last_message_at = msg.id, msg.created_at
        author.last_read_id = max(author.last_read_id, msg.id)
    if conv.is_direct:
        Membership.query.filter_by(conversation_id=conv.id, hidden=True).update({"hidden": False})


def post(conv: Conversation, author: Membership, raw_text, thread_id=None, **opts) -> Message:
    """A new message from author. opts: broadcast, file_ids, kind, local_id."""
    files_wanted = opts.get("file_ids") or []
    text = _text(raw_text, allow_empty=bool(files_wanted))
    root = _thread_root(conv, thread_id)
    msg = Message(
        conversation_id=conv.id,
        user_id=author.user_id,
        thread_id=root.id if root else None,
        broadcast=bool(root and opts.get("broadcast")),
        kind=opts.get("kind", "text"),
        text=text,
        created_at=utcnow(),
    )
    db.session.add(msg)
    db.session.flush()
    files = _attach(msg, conv, files_wanted)
    mentioned = _mentions(msg, conv)
    if root is not None:
        _after_reply(msg, root, mentioned)
    _touch_conversation(conv, msg, author)
    index(msg, files)
    db.session.commit()
    _publish_new(msg, root, opts.get("local_id"))
    notify.message_posted(msg, conv, mentioned)
    return msg


def post_system(conv: Conversation, user_id: int, text: str) -> Message:
    """ "joined", "set the topic: ..." and the like, in the conversation's history."""
    msg = Message(conversation_id=conv.id, user_id=user_id, kind="system", text=text, created_at=utcnow())
    db.session.add(msg)
    db.session.flush()
    conv.last_message_id, conv.last_message_at = msg.id, msg.created_at
    db.session.commit()
    _publish_new(msg, None, None)
    return msg


def _publish_new(msg: Message, root: Message | None, local_id) -> None:
    event = {"type": "message.new", "message": message_json(msg)}
    if local_id:
        event["local_id"] = str(local_id)[:64]
    events.to_conversation(msg.conversation_id, event)
    if root is not None:
        updated(root)


def updated(msg: Message) -> None:
    events.to_conversation(msg.conversation_id, {"type": "message.updated", "message": message_json(msg)})


def edit(msg: Message, conv: Conversation, raw_text) -> Message:
    if msg.user_id != current_user.id or msg.kind == "system":
        refuse("You can only edit your own messages.", 403)
    if msg.deleted_at is not None:
        refuse("That message was deleted.", 404)
    msg.text = _text(raw_text, allow_empty=bool(msg.files))
    msg.edited_at = utcnow()
    _mentions(msg, conv)
    index(msg, msg.files)
    db.session.commit()
    updated(msg)
    return msg


def delete(msg: Message, conv: Conversation) -> None:
    """Gone for everyone. A thread's first message stays as a placeholder
    while it has replies, so the thread can still be read."""
    if msg.user_id != current_user.id and not current_user.is_admin:
        refuse("You can only delete your own messages.", 403)
    if msg.deleted_at is not None:
        return
    for f in list(msg.files):
        storage.delete(f.storage_key)
        db.session.delete(f)
    msg.reactions.clear()
    msg.text, msg.deleted_at, msg.pinned_at = "", utcnow(), None
    Mention.query.filter_by(message_id=msg.id).delete()
    SearchToken.query.filter_by(message_id=msg.id).delete()
    root = db.session.get(Message, msg.thread_id) if msg.thread_id else None
    if root is not None:
        root.reply_count = max(0, root.reply_count - 1)
    db.session.commit()
    updated(msg)
    if root is not None:
        updated(root)
