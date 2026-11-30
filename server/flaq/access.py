"""Who may see and do what in a conversation. Every route that takes a
conversation or message id goes through here, so the rules live once.

Something a person may not see is a 404, not a 403: whether a private
channel or someone else's direct message exists is not theirs to learn.
"""

from flask import abort
from flask_login import current_user

from . import permissions
from .i18n import _
from .models import Conversation, Membership, Message, db
from .validation import refuse


def membership(conversation_id: int, user_id: int | None = None) -> Membership | None:
    uid = user_id if user_id is not None else current_user.id
    return Membership.query.filter_by(conversation_id=conversation_id, user_id=uid).first()


def visible_conversation(conversation_id: int) -> tuple[Conversation, Membership | None]:
    """The conversation and the user's membership, if they may read it: a
    member of a direct message, or anyone who may view a channel."""
    conv = db.session.get(Conversation, conversation_id)
    if conv is None:
        abort(404)
    mine = membership(conv.id)
    if conv.is_direct and mine is None:
        abort(404)
    if conv.is_channel and not permissions.can(current_user, conv, "view_channel"):
        abort(404)
    return conv, mine


def manageable_conversation(conversation_id: int) -> Conversation:
    """A channel someone with Manage Roles on the server may change even
    when its overwrites hide it from them (permissions.py's note); for
    anyone else, a channel they may see."""
    conv = db.session.get(Conversation, conversation_id)
    if conv is not None and conv.is_channel and permissions.can(current_user, None, "manage_roles"):
        return conv
    return visible_conversation(conversation_id)[0]


def member_conversation(conversation_id: int) -> tuple[Conversation, Membership]:
    """For acting in it: they must have joined."""
    conv, mine = visible_conversation(conversation_id)
    if mine is None:
        refuse(_("Join the channel first."), 403)
    return conv, mine


def writable_conversation(conversation_id: int) -> tuple[Conversation, Membership]:
    conv, mine = member_conversation(conversation_id)
    if conv.archived_at is not None:
        refuse(_("This channel is archived. Nothing more can be posted in it."), 403)
    return conv, mine


def visible_message(message_id: int) -> tuple[Message, Conversation, Membership | None]:
    msg = db.session.get(Message, message_id)
    if msg is None:
        abort(404)
    conv, mine = visible_conversation(msg.conversation_id)
    return msg, conv, mine


def can_manage(conv: Conversation, mine: Membership | None) -> bool:
    """Rename, archive and arrange: Manage Channels there, or its owner."""
    return permissions.can(current_user, conv, "manage_channels") or (
        mine is not None and mine.role == "owner"
    )


def require_manage(conv: Conversation, mine: Membership | None) -> None:
    if not conv.is_channel:
        refuse(_("Direct messages have no settings to change."))
    if not can_manage(conv, mine):
        refuse(_("Only the channel's owner or an admin can do that."), 403)
