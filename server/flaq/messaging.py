"""Posting, editing and deleting messages, and what each one sets off.

Routes and the slash commands call these; they check what only the message
can tell (who wrote it, whether a thread exists), change the database,
commit, and then publish. Who may act in the conversation at all is
``access.py``'s to decide, before these are called.
"""

import json
import re

from flask_login import current_user

from . import events, gates, permissions, storage, system_events, webhooks
from .i18n import _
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


MAX_CT = 1_400_000  # base64url: 40,000 characters of text and file entries with previews
MAX_TOKENS = 3000
TOKEN_RE = re.compile(r"^[0-9a-f]{16}$")


def clean_cipher(raw, conv: Conversation) -> str:
    """The sealed message, checked for shape and for the conversation's
    current key. The server can't read it, so that is all it can check."""
    if conv.needs_rotation or conv.current_epoch == 0:
        refuse(_("This conversation needs a new key first."), 409)
    # Whole numbers only: true == 1 in Python, but "true" in a label opens nothing.
    numbers = isinstance(raw, dict) and all(type(raw.get(f)) is int for f in ("v", "epoch", "kv"))
    if not numbers or raw["v"] != 1:
        refuse(_("That message is not sealed the way this server expects. Update the app."))
    if raw.get("epoch") != conv.current_epoch:
        refuse(_("This conversation's key changed. Sending again."), 409)
    if raw.get("kv") != current_user.keys_version:
        refuse(_("Your keys changed. Sign in again."), 409)
    shape = {"iv": 24, "ct": MAX_CT, "sig": 100}
    if any(not isinstance(raw.get(f), str) or not 0 < len(raw[f]) <= n for f, n in shape.items()):
        refuse(_("That message could not be read, or is too long."))
    fields = {"v": 1, "epoch": raw["epoch"], "kv": raw["kv"], **{f: raw[f] for f in shape}}
    return json.dumps(fields, separators=(",", ":"))


def clean_tokens(raw) -> list[str]:
    tokens = raw if isinstance(raw, list) else []
    if len(tokens) > MAX_TOKENS or not all(isinstance(t, str) and TOKEN_RE.match(t) for t in tokens):
        refuse(_("That message's search index could not be read."))
    return sorted(set(tokens))


def _ids(raw: list, problem: str, status: int = 400) -> list[int]:
    """Ids a client sent, which may be anything: integers, or a refusal."""
    try:
        return [int(i) for i in raw]
    except (TypeError, ValueError):
        refuse(problem, status)


def _thread_root(conv: Conversation, thread_id) -> Message | None:
    if not thread_id:
        return None
    (root_id,) = _ids([thread_id], _("That thread is not in this conversation."), 404)
    root = db.session.get(Message, root_id)
    if root is None or root.conversation_id != conv.id or root.thread_id is not None:
        refuse(_("That thread is not in this conversation."), 404)
    if root.kind == "system":
        refuse(_("System messages cannot be replied to."))
    return root


def _answered(conv: Conversation, root: Message | None, raw) -> int | None:
    """The message an inline reply answers: in this conversation, and in
    the same thread or, outside one, also outside it."""
    if raw is None:
        return None
    (answered_id,) = _ids([raw], _("That message is not in this conversation."), 404)
    answered = db.session.get(Message, answered_id)
    place = root.id if root else None
    if (
        answered is None
        or answered.conversation_id != conv.id
        or (answered.thread_id or None) not in (place, None)
    ):
        refuse(_("That message is not in this conversation."), 404)
    if answered.kind == "system":
        refuse(_("System messages cannot be replied to."))
    return answered.id


def _attach(msg: Message, conv: Conversation, file_ids, perm: str = "attach_files") -> list[File]:
    """The files the app uploaded for the message: what it carries, or with
    perm "embed_links", its link previews' pictures."""
    ids = _ids(
        file_ids if isinstance(file_ids, list) else [], _("One of the files is gone. Upload it again.")
    )
    ids = ids[:MAX_FILES]
    if not ids:
        return []
    if conv.is_channel and not permissions.can(current_user, conv, perm):
        if perm == "embed_links":
            refuse(_("You don't have permission to embed links here."), 403)
        refuse(_("You don't have permission to attach files here."), 403)
    files = File.query.filter(File.id.in_(ids), File.user_id == msg.user_id, File.message_id.is_(None)).all()
    if len(files) != len(set(ids)):
        refuse(_("One of the files is gone. Upload it again."))
    for f in files:
        f.message_id, f.conversation_id, f.embed = msg.id, conv.id, perm == "embed_links"
    return files


def index(msg: Message, tokens: list[str]) -> None:
    """Replace the message's blind-index entries with the ones its app sent."""
    SearchToken.query.filter_by(message_id=msg.id).delete()
    for token in tokens:
        db.session.add(SearchToken(message_id=msg.id, conversation_id=msg.conversation_id, token=token))


def _mentions(msg: Message, conv: Conversation, named_raw, mention_all) -> set[int]:
    """Record who the message calls on, as its app declared (the server can't
    read the text). Direct messages call on everyone in them by being sent."""
    msg.mention_all = mention_all if mention_all in ("here", "channel") else None
    if msg.mention_all and not permissions.can(current_user, conv, "mention_everyone"):
        msg.mention_all = None  # it shows, as in Discord, but calls on no one
    if conv.is_direct:
        return set()
    members = set(events.member_ids(conv.id))
    named = (
        set(_ids(named_raw if isinstance(named_raw, list) else [], _("Mentions must be people."))) & members
    )
    # Those named in the text, apart from everyone @channel adds: a muted
    # conversation still notifies them (the apps read named_ids).
    msg.named_ids = named - {msg.user_id}
    if msg.mention_all == "channel":
        named |= members
    elif msg.mention_all == "here":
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
    if (msg.thread_id is None or msg.broadcast) and msg.visible_to is None:
        conv.last_message_id, conv.last_message_at = msg.id, msg.created_at
        author.last_read_id = max(author.last_read_id, msg.id)
    if conv.is_direct:
        Membership.query.filter_by(conversation_id=conv.id, hidden=True).update({"hidden": False})


def post(conv: Conversation, author: Membership, data: dict) -> Message:
    """A new message from author. data, as the app sent it: cipher, thread_id,
    broadcast, file_ids, embed_file_ids, mentions, mention_all, tokens, local_id."""
    gates.check_post(conv, author, data)
    cipher = clean_cipher(data.get("cipher"), conv)
    tokens = clean_tokens(data.get("tokens"))
    root = _thread_root(conv, data.get("thread_id"))
    msg = Message(
        conversation_id=conv.id,
        user_id=author.user_id,
        thread_id=root.id if root else None,
        broadcast=bool(root and data.get("broadcast")),
        reply_to=_answered(conv, root, data.get("reply_to")),
        visible_to=gates.visible_to(conv, data.get("visible_to")),
        cipher=cipher,
        created_at=utcnow(),
    )
    db.session.add(msg)
    db.session.flush()
    _attach(msg, conv, data.get("file_ids"))
    _attach(msg, conv, data.get("embed_file_ids"), "embed_links")
    mentioned = _mentions(msg, conv, data.get("mentions"), data.get("mention_all"))
    from . import threads

    if root is None and conv.channel_type in threads.FORUMS:
        threads.start_post(msg, conv, data)
    from . import polls

    polls.start(msg, data.get("poll"))
    if root is not None:
        _after_reply(msg, root, mentioned)
        threads.reopened(root)
    _touch_conversation(conv, msg, author)
    index(msg, tokens)
    db.session.commit()
    _publish_new(msg, root, data.get("local_id"))
    return msg


def post_system(conv: Conversation, user_id: int, event: dict) -> Message:
    """ "joined", "set the topic: ..." and the like, in the conversation's history."""
    text = system_events.english(event, conv.is_channel)
    msg = Message(
        conversation_id=conv.id,
        user_id=user_id,
        kind="system",
        text=text[:400],
        event=json.dumps(event),
        created_at=utcnow(),
    )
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
    gates.publish(msg, event)
    if root is not None:
        updated(root)


def updated(msg: Message) -> None:
    gates.publish(msg, {"type": "message.updated", "message": message_json(msg)})


def edit(msg: Message, conv: Conversation, data: dict) -> Message:
    if msg.user_id != current_user.id or msg.kind == "system":
        refuse(_("You can only edit your own messages."), 403)
    if msg.deleted_at is not None:
        refuse(_("That message was deleted."), 404)
    msg.cipher, msg.embed_cipher = clean_cipher(data.get("cipher"), conv), None
    msg.edited_at = utcnow()
    _attach(msg, conv, data.get("embed_file_ids"), "embed_links")
    _mentions(msg, conv, data.get("mentions"), data.get("mention_all"))
    index(msg, clean_tokens(data.get("tokens")))
    db.session.commit()
    updated(msg)
    return msg


def delete(msg: Message, conv: Conversation, force: bool = False) -> None:
    """Gone for everyone. A thread's first message stays as a placeholder
    while it has replies, so the thread can still be read. `force`: a ban's."""
    if (
        not force
        and msg.user_id != current_user.id
        and not permissions.can(current_user, conv, "manage_messages")
    ):
        refuse(_("You can only delete your own messages."), 403)
    if msg.deleted_at is not None:
        return
    for f in list(msg.files):
        storage.delete(f.storage_key)
        db.session.delete(f)
    msg.reactions.clear()
    msg.cipher, msg.embed_cipher, msg.deleted_at, msg.pinned_at = None, None, utcnow(), None
    webhooks.forget(msg)
    Mention.query.filter_by(message_id=msg.id).delete()
    SearchToken.query.filter_by(message_id=msg.id).delete()
    root = db.session.get(Message, msg.thread_id) if msg.thread_id else None
    if root is not None:
        root.reply_count = max(0, root.reply_count - 1)
    db.session.commit()
    updated(msg)
    if root is not None:
        updated(root)
