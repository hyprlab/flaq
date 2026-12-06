"""What each person may do, as Discord decides it (docs/API.md#roles).

A person's server permissions are @everyone's and those of every role they
hold, together; a server admin (`is_admin`), or anyone with Administrator,
has them all. In a channel, overwrites then apply: the category's, then the
channel's own, each first for @everyone, then for the person's roles taken
together, then for the person. A channel's members are exactly the people who
may view it, so its keys go to them and no one else (sync).

One difference from Discord, for end-to-end encryption: overwrites still
decide whether an admin sees a channel. A private channel stays private from
admins outside it, who would otherwise hold its keys without anyone in it
knowing; an admin who wants in grants it, openly, as anyone with Manage Roles
can.
"""

from flask import g, has_app_context
from sqlalchemy import func

from . import epochs, events
from .models import Conversation, MemberRole, Membership, Overwrite, Role, Setting, User, db, get_setting

NAMES = (
    "view_channel",
    "send_messages",
    "send_in_threads",
    "create_threads",
    "attach_files",
    "add_reactions",
    "mention_everyone",
    "read_history",
    "pin_messages",
    "manage_messages",
    "manage_threads",
    "manage_channels",
    "manage_roles",
    "manage_emoji",
    "manage_nicknames",
    "change_nickname",
    "create_invite",
    "kick_members",
    "ban_members",
    "moderate_members",
    "view_audit_log",
    "manage_server",
    "administrator",
    # Added since; a new one goes last, so the bits above keep their meaning.
    "embed_links",
    "manage_webhooks",
    # Voice and stage channels, and calls (calls.py).
    "connect",
    "speak",
    "stream",
    "use_vad",
    "priority_speaker",
    "mute_members",
    "deafen_members",
    "move_members",
    "request_to_speak",
    "use_soundboard",
    "set_voice_channel_status",
)
BIT = {name: 1 << n for n, name in enumerate(NAMES)}
ALL = (1 << len(NAMES)) - 1
VIEW, SEND, SEND_IN_THREADS = BIT["view_channel"], BIT["send_messages"], BIT["send_in_threads"]


def bits(names: str) -> int:
    """The permissions named, separated by spaces."""
    return sum(BIT[n] for n in names.split())


# What @everyone may do on a new server, as Discord sets it, and pinning.
EVERYONE = bits(
    "view_channel send_messages send_in_threads create_threads attach_files embed_links add_reactions "
    "mention_everyone read_history pin_messages change_nickname create_invite "
    "connect speak stream use_vad request_to_speak use_soundboard set_voice_channel_status"
)
# In a direct or group message, everyone may do what a conversation allows.
DIRECT = ALL & ~bits(
    "manage_channels manage_roles administrator manage_webhooks priority_speaker mute_members deafen_members "
    "move_members set_voice_channel_status"
)


# How many of NAMES a server's @everyone has had its defaults for: 23 before
# the first was added later.
KNOWN = "permissions_known"


def grant_new_defaults() -> bool:
    """Gives @everyone each permission added since, where EVERYONE has it,
    once (an admin may take it away after). True when there was any."""
    known = int(get_setting(KNOWN) or 23)
    if known >= len(NAMES):
        return False
    role = Role.query.filter_by(is_default=True).first()
    if role is not None:
        role.permissions |= sum(BIT[n] for n in NAMES[known:]) & EVERYONE
    db.session.merge(Setting(key=KNOWN, value=str(len(NAMES))))
    return True


def everyone() -> Role:
    """The @everyone role, made with the server's first need of it."""
    role = Role.query.filter_by(is_default=True).first()
    if role is None:
        role = Role(name="@everyone", permissions=EVERYONE, is_default=True, position=0)
        db.session.add(role)
        db.session.commit()
    return role


# The built-in roles' colors: Flaq's violet for Admin, amber for Owner.
ADMIN_COLOR, OWNER_COLOR = 0x7C5CFF, 0xE8A33D
# The setting naming the server's owner.
OWNER = "owner_id"


def admin_role() -> Role:
    """The Admin role, made with the server's first need of it, above every
    other: the server's admins hold it, with every permission."""
    return _builtin("is_admin_role", "Admin", ADMIN_COLOR, hoist=True)


def owner_role() -> Role:
    """The Owner role, above Admin: the server's owner holds it."""
    admin_role()
    return _builtin("is_owner_role", "Owner", OWNER_COLOR, hoist=False)


def _builtin(flag: str, name: str, color: int, hoist: bool) -> Role:
    cache = _cache()
    if flag in cache:
        return cache[flag]
    role = Role.query.filter_by(**{flag: True}).first()
    if role is None:
        top = db.session.query(func.max(Role.position)).scalar() or 0
        role = Role(name=name, color=color, hoist=hoist, position=top + 1, permissions=BIT["administrator"])
        setattr(role, flag, True)
        db.session.add(role)
        db.session.commit()
    cache[flag] = role
    return role


def owner_id() -> int | None:
    """The server's owner: whoever made it, until they hand it to another
    admin (owner.py). A server made before there was one takes its first admin."""
    cache = _cache()
    if OWNER not in cache:
        raw = get_setting(OWNER)
        if raw is None:
            raw = db.session.query(func.min(User.id)).filter(User.is_admin.is_(True)).scalar()
            if raw is not None:
                db.session.merge(Setting(key=OWNER, value=str(raw)))
                db.session.commit()
        cache[OWNER] = int(raw) if raw is not None else None
    return cache[OWNER]


def _cache() -> dict:
    if not has_app_context():
        return {}
    if not hasattr(g, "flaq_permissions"):
        g.flaq_permissions = {}
    return g.flaq_permissions


def forget() -> None:
    """After a change to roles or overwrites, within the same request."""
    if has_app_context() and hasattr(g, "flaq_permissions"):
        g.flaq_permissions.clear()


def role_ids(user_id: int) -> set[int]:
    """The roles the person holds, Admin included for an admin and Owner for the owner."""
    held = {r for (r,) in db.session.query(MemberRole.role_id).filter_by(user_id=user_id)}
    user = db.session.get(User, user_id)
    if user is not None:
        held |= builtin_ids(user)
    return held


def builtin_ids(user: User) -> set[int]:
    """Admin and Owner, those the person holds."""
    held = {admin_role().id} if user.is_admin else set()
    if user.is_admin and user.id == owner_id():
        held.add(owner_role().id)
    return held


def server(user: User) -> int:
    """The person's permissions on the server, before any channel's overwrites."""
    cache, key = _cache(), ("server", user.id)
    if key in cache:
        return cache[key]
    if user.is_admin:
        cache[key] = ALL
        return ALL
    mine = role_ids(user.id)
    perms = everyone().permissions
    for (bits,) in db.session.query(Role.permissions).filter(Role.id.in_(mine)) if mine else []:
        perms |= bits
    cache[key] = ALL if perms & BIT["administrator"] else perms
    return cache[key]


def _apply(perms: int, rows: list[Overwrite], everyone_id: int, mine: set[int], user_id: int) -> int:
    """One place's overwrites: @everyone's, then the roles', then the person's."""
    for row in rows:
        if row.role_id == everyone_id:
            perms = (perms & ~row.deny) | row.allow
    allow = deny = 0
    for row in rows:
        if row.role_id in mine:
            allow, deny = allow | row.allow, deny | row.deny
    perms = (perms & ~deny) | allow
    for row in rows:
        if row.user_id == user_id:
            perms = (perms & ~row.deny) | row.allow
    return perms


def in_channel(user: User, conv: Conversation) -> int:
    """The person's permissions in a conversation."""
    if conv.is_direct:
        return DIRECT
    cache, key = _cache(), (user.id, conv.id)
    if key in cache:
        return cache[key]
    perms = server(user)
    base, mine = everyone().id, role_ids(user.id)
    places = [Overwrite.query.filter_by(conversation_id=conv.id).all()]
    if conv.category_id:
        places.insert(0, Overwrite.query.filter_by(category_id=conv.category_id).all())
    seen = perms
    for rows in places:
        seen = _apply(seen, rows, base, mine, user.id)
    # An admin keeps every permission but seeing it (the module's note).
    perms = (perms & ~VIEW) | (seen & VIEW) if perms == ALL else seen
    cache[key] = perms
    return perms


def can(user: User, conv: Conversation | None, name: str) -> bool:
    perms = in_channel(user, conv) if conv is not None else server(user)
    return bool(perms & BIT[name])


def sync(conv_ids=None, user_ids=None, quiet: bool = False) -> None:
    """Makes the members of these channels (all, if None) among these people
    (everyone active, if None) exactly those who may view them: added with
    nothing unread, or removed, and their keys rotated (docs/ENCRYPTION.md)."""
    forget()
    convs = Conversation.query.filter(
        Conversation.kind.in_(("channel", "private")), Conversation.archived_at.is_(None)
    )
    if conv_ids is not None:
        convs = convs.filter(Conversation.id.in_(list(conv_ids)))
    people = User.query.filter(User.is_active.is_(True))
    if user_ids is not None:
        people = people.filter(User.id.in_(list(user_ids)))
    people = people.all()
    changed: list[tuple[Conversation, list[int], list[int]]] = []
    for conv in convs.all():
        present = {m.user_id: m for m in Membership.query.filter_by(conversation_id=conv.id)}
        added, removed = [], []
        for user in people:
            sees = bool(in_channel(user, conv) & VIEW)
            if sees and user.id not in present:
                db.session.add(
                    Membership(conversation_id=conv.id, user_id=user.id, last_read_id=conv.last_message_id)
                )
                added.append(user.id)
            elif not sees and user.id in present:
                db.session.delete(present[user.id])
                conv.needs_rotation = True
                removed.append(user.id)
        if added or removed:
            changed.append((conv, added, removed))
    db.session.commit()
    if not quiet:
        _tell(changed)


def _tell(changed) -> None:
    from .channels import conversation_event

    for conv, added, removed in changed:
        for uid in removed:
            events.to_user(uid, {"type": "conversation.removed", "conversation_id": conv.id})
        if added:
            conversation_event(conv, added, "conversation.added")
            # The members' apps share the conversation's keys with the newcomers.
            epochs.needed([conv.id], set(events.member_ids(conv.id)) - set(added))
