"""The JSON shape of everything, as the web client and the native apps read
it (docs/API.md). Times are ISO 8601 UTC with a Z; ids are integers."""

import json
from collections import defaultdict

from flask import has_request_context, url_for
from flask_login import current_user

from .models import Conversation, File, Membership, Message, User, WebhookKey, db
from .models.base import iso, utcnow


def _role_ids(u: User) -> list[int]:
    """The roles a person holds, Admin included for an admin and Owner for the owner."""
    from .permissions import builtin_ids

    return sorted({r.role_id for r in u.member_roles} | builtin_ids(u))


def _is_owner(u: User) -> bool:
    from .permissions import owner_id

    return u.is_admin and u.id == owner_id()


def user_json(u: User) -> dict:
    status_live = u.status_expires_at is None or u.status_expires_at > utcnow()
    return {
        "id": u.id,
        "handle": u.handle,
        "name": u.name or "",
        "display_name": u.display_name,
        "nickname": u.nickname or "",
        "title": u.title or "",
        "is_admin": u.is_admin,
        "is_owner": _is_owner(u),
        "is_bot": u.is_bot,
        "role_ids": _role_ids(u),
        "is_active": u.is_active,
        "avatar_url": url_for("people.avatar", user_id=u.id, v=u.avatar_version) if u.avatar else None,
        "status": {
            "emoji": u.status_emoji if status_live else "",
            "text": u.status_text if status_live else "",
            "expires_at": iso(u.status_expires_at) if status_live else None,
        },
        "away": u.away,
        "pronouns": u.pronouns or "",
        "bio": u.bio or "",
        "accent_color": u.accent_color,
        "banner_url": url_for("people.banner", user_id=u.id, v=u.banner_version) if u.banner else None,
        "joined_at": iso(u.created_at),
        "timeout_until": iso(u.timeout_until) if u.timeout_until and u.timeout_until > utcnow() else None,
        "dnd_until": iso(u.dnd_until) if u.dnd_until and u.dnd_until > utcnow() else None,
        "timezone": u.timezone or "",
        # The identity apps wrap keys for and check signatures with; null
        # until the person's first sign-in (docs/ENCRYPTION.md).
        "public_key": u.public_key,
        "signing_key": u.signing_key,
        # Accounts across servers (docs/IDENTITY.md): the permanent id the
        # security code is made from, and for an account from another home,
        # that home and the account's name there.
        "account": u.account_id,
        "home": u.home,
        "home_name": u.home_name,
        "keys_version": u.keys_version,
    }


def me_json(u: User) -> dict:
    data = user_json(u)
    data.update(
        email=u.username,
        presence=u.presence,
        theme=u.theme,
        notify=u.notify,
        notify_sound=u.notify_sound,
        enter_sends=u.enter_sends,
        compact=u.compact,
        suppress_everyone=u.suppress_everyone,
        suppress_roles=u.suppress_roles,
        allow_dms=u.allow_dms,
        allow_friend_requests=u.allow_friend_requests,
        rules_accepted=u.rules_accepted_at is not None,
        onboarded=u.onboarded,
    )
    return data


def membership_json(m: Membership | None) -> dict | None:
    if m is None:
        return None
    return {
        "role": m.role,
        "last_read_id": m.last_read_id,
        "notify": m.notify,
        "muted": m.muted and (m.muted_until is None or m.muted_until > utcnow()),
        "muted_until": iso(m.muted_until) if m.muted and m.muted_until else None,
        "starred": m.starred,
        "hidden": m.hidden,
    }


def overwrite_json(o) -> dict:
    return {"role_id": o.role_id, "user_id": o.user_id, "allow": o.allow, "deny": o.deny}


def conversation_json(c: Conversation, mine: Membership | None, member_ids=None, counts=None) -> dict:
    from . import permissions
    from .models import Overwrite

    unread, mentions = (counts or {}).get(c.id, (0, 0))
    viewer = mine.user if mine is not None else current_user
    overwrites = [] if c.is_direct else Overwrite.query.filter_by(conversation_id=c.id).all()
    data = {
        "id": c.id,
        "kind": c.kind,
        "name": c.name or "",
        "topic": c.topic,
        "purpose": c.purpose,
        "is_default": c.is_default,
        "archived": c.archived_at is not None,
        "created_by": c.created_by,
        "created_at": iso(c.created_at),
        "last_message_id": c.last_message_id,
        "last_message_at": iso(c.last_message_at),
        "current_epoch": c.current_epoch,
        "needs_rotation": c.needs_rotation,
        "category_id": c.category_id,
        "position": c.position,
        "channel_type": c.channel_type,
        "slowmode": c.slowmode,
        "forum_tags": json.loads(c.forum_tags or "[]"),
        "bitrate": c.bitrate,
        "user_limit": c.user_limit,
        "video_quality": c.video_quality,
        "voice_status": c.voice_status,
        "membership": membership_json(mine),
        # What the person it is for may do in it, and the channel's overwrites
        # (docs/API.md#roles).
        "permissions": permissions.in_channel(viewer, c),
        "overwrites": [
            {"role_id": o.role_id, "user_id": o.user_id, "allow": o.allow, "deny": o.deny} for o in overwrites
        ],
        "unread": unread,
        "mentions": mentions,
    }
    if member_ids is not None:
        data["member_ids"] = member_ids
        data["member_count"] = len(member_ids)
    return data


def file_json(f: File) -> dict:
    """What the server knows of a file. Its name, type and key are in the
    encrypted message that carries it, under the same id."""
    return {
        "id": f.id,
        "size": f.size,
        "kind": f.kind,
        "user_id": f.user_id,
        "conversation_id": f.conversation_id,
        "message_id": f.message_id,
        "url": url_for("files.download", file_id=f.id),
        "created_at": iso(f.created_at),
    }


def reactions_json(m: Message) -> list[dict]:
    """Grouped by emoji, in the order each was first used."""
    groups: dict[str, list[int]] = defaultdict(list)
    for r in sorted(m.reactions, key=lambda r: r.id):
        groups[r.emoji].append(r.user_id)
    return [{"emoji": e, "user_ids": ids, "count": len(ids)} for e, ids in groups.items()]


def _webhook_key(m: Message) -> dict | None:
    """The reader's wrapped key to a webhook's message the server sealed,
    with whom it is for: an event another member's request sends goes to
    everyone alike, and their key opens nothing for the rest."""
    if not has_request_context() or not current_user.is_authenticated:
        return None
    row = db.session.get(WebhookKey, (m.id, current_user.id))
    return {"for": current_user.id, **json.loads(row.wrapped)} if row else None


def message_json(m: Message) -> dict:
    deleted = m.deleted_at is not None
    return {
        "id": m.id,
        "conversation_id": m.conversation_id,
        "user_id": m.user_id,
        "thread_id": m.thread_id,
        "broadcast": m.broadcast,
        "reply_to": m.reply_to,
        "visible_to": m.visible_to,
        "kind": m.kind,
        # A person's message is ciphertext; only system lines have text.
        "cipher": None if deleted or not m.cipher else json.loads(m.cipher),
        "embed_cipher": None if deleted or not m.embed_cipher else json.loads(m.embed_cipher),
        "sealed_by": m.sealed_by,
        "text": "" if deleted else m.text,
        "event": json.loads(m.event) if m.event and not deleted and m.kind == "system" else None,
        # A webhook's message: {webhook: {id, name}, sealed} until a member's
        # app seals it again (from before: {webhook, content, embeds}), then
        # {webhook}; webhook_key is the reader's wrapped key to it.
        "webhook": json.loads(m.event) if m.event and not deleted and m.kind == "webhook" else None,
        "webhook_key": _webhook_key(m) if m.kind == "webhook" and not deleted and not m.cipher else None,
        "mention_all": m.mention_all,
        "mentions": [] if deleted else sorted(r.user_id for r in m.mention_rows),
        "created_at": iso(m.created_at),
        "edited_at": iso(m.edited_at),
        "deleted": deleted,
        "reply_count": m.reply_count,
        "last_reply_at": iso(m.last_reply_at),
        "reply_user_ids": m.reply_user_ids,
        "pinned": m.pinned_at is not None,
        "pinned_by": m.pinned_by,
        "reactions": [] if deleted else reactions_json(m),
        "files": [] if deleted else [file_json(f) for f in m.files],
        "thread": thread_json(m),
        "poll": None if deleted else _poll(m),
    }


def _poll(m: Message) -> dict | None:
    from .polls import poll_json

    return poll_json(m)


def thread_json(m: Message) -> dict | None:
    """A message that starts a thread: the thread's sealed name, who gave it,
    whether it is archived, after how many quiet minutes it archives itself,
    and a forum post's tags. None for a reply."""
    if m.thread_id is not None:
        return None
    return {
        "name": json.loads(m.thread_name) if m.thread_name else None,
        "by": m.thread_by,
        "archived": m.thread_archived_at is not None,
        "archive_after": m.thread_archive_after,
        "tag_ids": json.loads(m.tag_ids or "[]"),
    }
