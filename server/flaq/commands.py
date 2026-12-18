"""Slash commands typed into the composer.

The app sends a command's name and its arguments; the arguments of these
are things the server sees anyway (a topic, a status). /me and /shrug change
a message's text, which the server never sees, so apps carry them out
themselves and seal the result as an ordinary message. A command answers
``{"ok": true, "command": ..., "notice": ...}``. The list is what ``GET
/api/v1/commands`` gives the composer's autocomplete.
"""

import re

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import channels, people_status, permissions
from .i18n import N_, _
from .models import Conversation, User, db
from .validation import refuse

bp = Blueprint("commands", __name__, url_prefix="/api/v1")

# Carried out by the apps: the server never sees message text.
IN_APP = ("me", "shrug")

# (name, usage, description): the usage and description are shown in the
# composer, so they are marked here and translated by listed().
COMMANDS = [
    # Translators: the hint after a slash command, for what to type after it.
    ("me", N_("[text]"), N_("Say something in the third person")),
    # Translators: the hint after a slash command, for what to type after it.
    ("shrug", N_("[message]"), N_("Add ¯\\_(ツ)_/¯ to your message")),
    ("topic", N_("[text]"), N_("Set the channel topic")),
    ("purpose", N_("[text]"), N_("Set the channel description")),
    # Translators: the hint after a slash command; keep it one word with dashes.
    ("rename", N_("[new-name]"), N_("Rename the channel")),
    # Translators: the hint after a slash command, for the people to add.
    ("invite", N_("@person ..."), N_("Add people to the channel")),
    # Translators: the hint after a slash command, for the channel to join.
    ("join", N_("#channel"), N_("Join a channel")),
    ("leave", "", N_("Leave the channel")),
    ("mute", "", N_("Mute or unmute the conversation")),
    ("away", "", N_("Set yourself away, or back")),
    # Translators: the hint after a slash command; keep :emoji: as it is.
    ("status", N_(":emoji: [text]"), N_("Set your status, or clear it")),
    # Translators: the hint after a slash command, for a number of minutes.
    ("dnd", N_("[minutes]"), N_("Pause notifications, or resume them")),
]


def listed() -> list[dict]:
    """The commands for the composer's autocomplete, in the asker's language."""
    return [{"name": n, "usage": _(u) if u else "", "description": _(d)} for n, u, d in COMMANDS]


@bp.get("/commands")
@login_required
def listing():
    return jsonify(commands=listed())


def _ids(rest: str, pattern: str) -> list[int]:
    return [int(i) for i in re.findall(pattern, rest)]


def _invite(conv, mine, rest, _thread):
    ids = _ids(rest, r"<@(\d+)>") + [
        u.id for u in User.query.filter(User.handle.in_(re.findall(r"@([\w.-]+)", rest.lower())))
    ]
    if not ids:
        refuse(_("Name who to invite: /invite @someone"))
    return {"ok": True, "command": "invite", "added": channels.add_members(conv, ids)}


def _join(conv, mine, rest, _thread):
    ids = _ids(rest, r"<#(\d+)>")
    name = rest.strip().lstrip("#").lower()
    target = db.session.get(Conversation, ids[0]) if ids else Conversation.query.filter_by(name=name).first()
    # Overwrites can hide even a public channel; one hidden from them is,
    # as in access.visible_conversation, not theirs to learn of.
    hidden = target is not None and not permissions.can(current_user, target, "view_channel")
    if target is None or target.kind != "channel" or hidden:
        refuse(_("There is no public channel by that name."))
    if target.archived_at is not None:
        refuse(_("That channel is archived."), 403)
    channels.add_members(target, [current_user.id])
    return {"ok": True, "command": "join", "conversation_id": target.id}


def _mute(conv, mine, rest, _thread):
    mine.muted = not mine.muted
    db.session.commit()
    channels.conversation_event(conv, [current_user.id])
    return {"ok": True, "command": "mute", "notice": _("Muted.") if mine.muted else _("Unmuted.")}


def _channel_only(fn):
    def wrapped(conv, mine, rest, thread):
        if not conv.is_channel:
            refuse(_("That command works in channels."))
        return fn(conv, mine, rest, thread)

    return wrapped


def _leave(conv, mine, rest, _thread):
    channels.remove_member(conv, current_user.id)
    return {"ok": True, "command": "leave"}


def _text_field(field):
    def run(conv, mine, rest, _thread):
        channels.set_text(conv, field, rest)
        return {"ok": True, "command": field}

    return run


def _rename(conv, mine, rest, _thread):
    from .access import require_manage

    require_manage(conv, mine)
    channels.rename(conv, rest)
    return {"ok": True, "command": "rename"}


HANDLERS = {
    "topic": _channel_only(_text_field("topic")),
    "purpose": _channel_only(_text_field("purpose")),
    "rename": _channel_only(_rename),
    "invite": _channel_only(_invite),
    "join": _join,
    "leave": _channel_only(_leave),
    "mute": _mute,
    "away": lambda c, m, rest, t: people_status.toggle_away(),
    "status": lambda c, m, rest, t: people_status.from_command(rest),
    "dnd": lambda c, m, rest, t: people_status.dnd_command(rest),
}


def run(conv, mine, name, args, thread_id):
    name = name.strip().lstrip("/").lower() if isinstance(name, str) else ""
    rest = args.strip() if isinstance(args, str) else ""
    handler = HANDLERS.get(name)
    if name in IN_APP or handler is None:
        refuse(
            _("/%(name)s is not a command. To send it as a message, start it with a space.") % {"name": name}
        )
    if thread_id and name in ("topic", "purpose", "rename"):
        refuse(_("/%(name)s works in the channel, not in a thread.") % {"name": name})
    return handler(conv, mine, rest, thread_id)
