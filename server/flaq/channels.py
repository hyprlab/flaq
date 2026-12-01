"""Making conversations and changing who is in them.

Channels have names; direct and group messages are found by who is in them
(``dm_key``), so opening one with the same people twice finds the first.
Joining, leaving and renaming leave a system message in the history, as they
do in Slack, and every change is published to the people it concerns.
"""

import re

from flask_login import current_user
from sqlalchemy import func

from . import events, messaging, permissions
from .i18n import N_, _, ngettext
from .models import CHANNEL_TYPES, Category, Conversation, Membership, Overwrite, User, db, utcnow
from .serialize import conversation_json
from .validation import refuse

NAME_RE = re.compile(r"^[a-z0-9][a-z0-9_-]{0,79}$")
MAX_GROUP = 9


def clean_name(raw) -> str:
    """Channel names as Slack has them: lower case, dashes for spaces."""
    name = re.sub(r"\s+", "-", (raw or "").strip().lower().lstrip("#")) if isinstance(raw, str) else ""
    if not NAME_RE.match(name):
        refuse(
            _("Channel names use lower-case letters, numbers, dashes and underscores, up to 80 characters.")
        )
    return name


def id_list(raw, problem: str = N_("Choose who to add.")) -> list[int]:
    """A list of user ids as the client sends it, or a refusal with
    `problem`, a message marked with N_."""
    if not isinstance(raw, list) or not all(type(i) is int for i in raw):
        refuse(_(problem))
    return raw


def _name_free(name: str, except_id: int | None = None) -> None:
    clash = Conversation.query.filter(
        Conversation.kind.in_(("channel", "private")), Conversation.name == name
    )
    if except_id:
        clash = clash.filter(Conversation.id != except_id)
    if clash.first() is not None:
        refuse(_("There is already a channel named #%(name)s.") % {"name": name}, 409)


def conversation_event(conv: Conversation, user_ids=None, kind: str = "conversation.updated") -> None:
    """Send each member their own view of the conversation (their membership differs)."""
    ids = events.member_ids(conv.id) if user_ids is None else user_ids
    member_ids = events.member_ids(conv.id)
    for m in Membership.query.filter(Membership.conversation_id == conv.id, Membership.user_id.in_(ids)):
        data = conversation_json(conv, m, member_ids if conv.is_direct else None)
        data["member_count"] = len(member_ids)
        events.to_user(m.user_id, {"type": kind, "conversation": data})


def _placing(channel_type, category_id) -> tuple[str, int | None, int]:
    """What a new channel is for, and its category and place at the end of it."""
    if channel_type not in CHANNEL_TYPES:
        refuse(_("That is not a kind of channel."))
    if category_id is not None and (
        type(category_id) is not int or db.session.get(Category, category_id) is None
    ):
        refuse(_("That category does not exist."), 404)
    last = db.session.query(func.max(Conversation.position)).filter(Conversation.category_id == category_id)
    return channel_type, category_id, (last.scalar() or 0) + 1


def create_channel(
    name: str,
    purpose: str = "",
    private: bool = False,
    default: bool = False,
    channel_type: str = "text",
    category_id: int | None = None,
) -> Conversation:
    name = clean_name(name)
    _name_free(name)
    channel_type, category_id, position = _placing(channel_type, category_id)
    conv = Conversation(
        channel_type=channel_type,
        category_id=category_id,
        position=position,
        kind="private" if private else "channel",
        name=name,
        purpose=purpose.strip()[:250] if isinstance(purpose, str) else "",
        created_by=current_user.id if current_user and current_user.is_authenticated else None,
        is_default=default and not private,
    )
    db.session.add(conv)
    db.session.flush()
    if conv.created_by:
        db.session.add(Membership(conversation_id=conv.id, user_id=conv.created_by, role="owner"))
    _first_overwrites(conv, private)
    db.session.commit()
    if conv.created_by:
        conversation_event(conv, [conv.created_by], "conversation.added")
    permissions.sync(conv_ids=[conv.id])
    return conv


def _first_overwrites(conv: Conversation, private: bool) -> None:
    """A private channel is hidden from @everyone but its maker; in an
    announcement channel @everyone replies in threads but doesn't post."""
    base = permissions.everyone().id
    if private:
        db.session.add(Overwrite(conversation_id=conv.id, role_id=base, allow=0, deny=permissions.VIEW))
        if conv.created_by:
            db.session.add(
                Overwrite(conversation_id=conv.id, user_id=conv.created_by, allow=permissions.VIEW, deny=0)
            )
    if conv.channel_type == "announcement":
        db.session.add(Overwrite(conversation_id=conv.id, role_id=base, allow=0, deny=permissions.SEND))


def let_view(conv: Conversation, user_ids, allow: bool) -> None:
    """A person's own overwrite on the channel, letting them view it or not."""
    for uid in user_ids:
        row = Overwrite.query.filter_by(conversation_id=conv.id, user_id=uid).first()
        if row is None:
            row = Overwrite(conversation_id=conv.id, user_id=uid, allow=0, deny=0)
            db.session.add(row)
        if allow:
            row.allow, row.deny = row.allow | permissions.VIEW, row.deny & ~permissions.VIEW
        else:
            row.allow, row.deny = row.allow & ~permissions.VIEW, row.deny | permissions.VIEW


def add_members(conv: Conversation, ids: list[int], announce: bool = True) -> list[int]:
    """Lets people who can't see the channel yet see it, which makes them
    members (permissions.sync). Returns who was added."""
    present = set(events.member_ids(conv.id))
    wanted = set(ids) - present
    users = User.query.filter(User.id.in_(wanted), User.is_active.is_(True)).all() if wanted else []
    let_view(conv, [u.id for u in users], True)
    db.session.commit()
    permissions.sync(conv_ids=[conv.id], user_ids=[u.id for u in users])
    added = sorted(set(events.member_ids(conv.id)) - present)
    if added:
        conversation_event(conv, list(present))
        if announce:
            for uid in added:
                messaging.post_system(conv, uid, {"type": "joined"})
    return added


def remove_member(conv: Conversation, user_id: int, by_self: bool = True) -> None:
    """Leaving hides the channel from your sidebar: as in Discord, whoever
    may see a channel is in it. Removing someone stops them seeing it, so
    they leave it and its keys rotate (permissions.sync)."""
    mine = Membership.query.filter_by(conversation_id=conv.id, user_id=user_id).first()
    if mine is None:
        return
    if conv.is_default and by_self:
        refuse(_("Everyone is in #%(name)s. It cannot be left.") % {"name": conv.name})
    if by_self:
        mine.hidden = True
        db.session.commit()
        conversation_event(conv, [user_id])
        return
    let_view(conv, [user_id], False)
    db.session.commit()
    permissions.sync(conv_ids=[conv.id], user_ids=[user_id])
    messaging.post_system(conv, user_id, {"type": "removed"})
    conversation_event(conv)


def join_default_channels(user: User) -> None:
    """Someone new is in every channel they may see."""
    permissions.sync(user_ids=[user.id])


def _takes_dms_from(other: User, user_id: int) -> bool:
    from .friends import kind_of

    return other.allow_dms or kind_of(other.id, user_id) == "friend"


def open_direct(people) -> Conversation:
    """The direct (two people, or yourself) or group conversation of exactly
    these people and the current user, made if it doesn't exist yet."""
    ids = sorted(set(id_list(people, N_("Choose who to message."))) | {current_user.id})
    if len(ids) > MAX_GROUP:
        refuse(
            ngettext(
                "Group messages hold up to %(n)s person. Create a private channel instead.",
                "Group messages hold up to %(n)s people. Create a private channel instead.",
                MAX_GROUP,
            )
            % {"n": MAX_GROUP}
        )
    found = User.query.filter(User.id.in_(ids), User.is_active.is_(True)).count()
    if found != len(ids):
        refuse(_("One of those people is not on this server anymore."), 404)
    key = ":".join(str(i) for i in ids)
    conv = Conversation.query.filter_by(dm_key=key).first()
    if conv is None and len(ids) == 2:
        from .friends import blocked_between

        other = db.session.get(User, next(i for i in ids if i != current_user.id))
        if blocked_between(*ids) or not _takes_dms_from(other, current_user.id):
            refuse(_("You can't message this person."), 403)
    if conv is None:
        conv = Conversation(kind="dm" if len(ids) <= 2 else "group", dm_key=key, created_by=current_user.id)
        db.session.add(conv)
        db.session.flush()
        for uid in ids:
            db.session.add(Membership(conversation_id=conv.id, user_id=uid))
        db.session.commit()
        conversation_event(conv, ids, "conversation.added")
    elif Membership.query.filter_by(conversation_id=conv.id, user_id=current_user.id, hidden=True).update(
        {"hidden": False}
    ):
        db.session.commit()
        conversation_event(conv, [current_user.id])
    return conv


def rename(conv: Conversation, raw) -> None:
    name = clean_name(raw)
    if name == conv.name:
        return
    _name_free(name, conv.id)
    from . import audit

    audit.record("channel.rename", "channel", conv.id, before=conv.name, name=name)
    conv.name = name
    db.session.commit()
    messaging.post_system(conv, current_user.id, {"type": "renamed", "name": name})
    conversation_event(conv)


def set_text(conv: Conversation, field: str, raw) -> None:
    """The topic or the purpose (description)."""
    value = (raw or "").strip()[:250] if isinstance(raw, str) else ""
    if getattr(conv, field) == value:
        return
    setattr(conv, field, value)
    db.session.commit()
    kind = {"topic": "topic", "purpose": "description"}[field]
    messaging.post_system(conv, current_user.id, {"type": kind, "value": value})
    conversation_event(conv)


SLOWMODES = (0, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 21600)


def set_slowmode(conv: Conversation, mine, seconds) -> None:
    """How long each person waits between messages here: Manage Channels."""
    from . import access, audit

    access.require_manage(conv, mine)
    if seconds not in SLOWMODES:
        refuse(_("Choose a slowmode from the list."))
    conv.slowmode = seconds
    audit.record("channel.slowmode", "channel", conv.id, seconds=seconds)
    db.session.commit()
    conversation_event(conv)


def archive(conv: Conversation, archived: bool) -> None:
    if conv.is_default and archived:
        refuse(_("#%(name)s is where everyone is. It cannot be archived.") % {"name": conv.name})
    if archived == (conv.archived_at is not None):
        return
    if not archived:
        conv.archived_at = None
        db.session.commit()
    messaging.post_system(conv, current_user.id, {"type": "archived" if archived else "unarchived"})
    if archived:
        conv.archived_at = utcnow()
        db.session.commit()
    conversation_event(conv)
