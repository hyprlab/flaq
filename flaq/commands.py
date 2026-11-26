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

from . import channels, people_status
from .models import Conversation, User, db
from .validation import refuse

bp = Blueprint("commands", __name__, url_prefix="/api/v1")

# Carried out by the apps: the server never sees message text.
IN_APP = ("me", "shrug")

COMMANDS = [
    ("me", "[text]", "Say something in the third person"),
    ("shrug", "[message]", "Add ¯\\_(ツ)_/¯ to your message"),
    ("topic", "[text]", "Set the channel topic"),
    ("purpose", "[text]", "Set the channel description"),
    ("rename", "[new-name]", "Rename the channel"),
    ("invite", "@person ...", "Add people to the channel"),
    ("join", "#channel", "Join a channel"),
    ("leave", "", "Leave the channel"),
    ("mute", "", "Mute or unmute the conversation"),
    ("away", "", "Set yourself away, or back"),
    ("status", ":emoji: [text]", "Set your status, or clear it"),
    ("dnd", "[minutes]", "Pause notifications, or resume them"),
]


@bp.get("/commands")
@login_required
def listing():
    return jsonify(commands=[{"name": n, "usage": u, "description": d} for n, u, d in COMMANDS])


def _ids(rest: str, pattern: str) -> list[int]:
    return [int(i) for i in re.findall(pattern, rest)]


def _invite(conv, mine, rest, _thread):
    ids = _ids(rest, r"<@(\d+)>") + [
        u.id for u in User.query.filter(User.handle.in_(re.findall(r"@([\w.-]+)", rest.lower())))
    ]
    if not ids:
        refuse("Name who to invite: /invite @someone")
    return {"ok": True, "command": "invite", "added": channels.add_members(conv, ids)}


def _join(conv, mine, rest, _thread):
    ids = _ids(rest, r"<#(\d+)>")
    name = rest.strip().lstrip("#").lower()
    target = db.session.get(Conversation, ids[0]) if ids else Conversation.query.filter_by(name=name).first()
    if target is None or target.kind != "channel":
        refuse("There is no public channel by that name.")
    if target.archived_at is not None:
        refuse("That channel is archived.", 403)
    channels.add_members(target, [current_user.id])
    return {"ok": True, "command": "join", "conversation_id": target.id}


def _mute(conv, mine, rest, _thread):
    mine.muted = not mine.muted
    db.session.commit()
    channels.conversation_event(conv, [current_user.id])
    return {"ok": True, "command": "mute", "notice": "Muted." if mine.muted else "Unmuted."}


def _channel_only(fn):
    def wrapped(conv, mine, rest, thread):
        if not conv.is_channel:
            refuse("That command works in channels.")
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
        refuse(f"/{name} isn't a command. To send it as a message, start it with a space.")
    if thread_id and name in ("topic", "purpose", "rename"):
        refuse(f"/{name} works in the channel, not in a thread.")
    return handler(conv, mine, rest, thread_id)
