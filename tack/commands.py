"""Slash commands typed into the composer.

``run`` answers None for ordinary text. A command answers a dict for the
client: ``{"message": ...}`` when it posted something, ``{"ok": true,
"command": ..., "notice": ...}`` otherwise. The list is what ``GET
/api/v1/commands`` gives the composer's autocomplete.
"""

import re

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import channels, messaging, people_status
from .models import Conversation, User, db
from .serialize import message_json
from .validation import refuse

bp = Blueprint("commands", __name__, url_prefix="/api/v1")

COMMAND_RE = re.compile(r"^/([a-z]+)(?:\s+(.*))?$", re.S)
SHRUG = r"¯\_(ツ)_/¯"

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


def _post(conv, mine, text, thread_id, kind="text"):
    return {"message": message_json(messaging.post(conv, mine, text, thread_id, kind=kind))}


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
    "me": lambda c, m, rest, t: _post(c, m, rest, t, kind="me"),
    "shrug": lambda c, m, rest, t: _post(c, m, f"{rest} {SHRUG}".strip(), t),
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


def run(conv, mine, text: str, thread_id):
    if not text.startswith("/"):
        return None
    match = COMMAND_RE.match(text.rstrip())
    if not match or "/" in text.split()[0][1:]:
        return None
    name, rest = match.group(1), (match.group(2) or "").strip()
    handler = HANDLERS.get(name)
    if handler is None:
        refuse(f"/{name} isn't a command. To send it as a message, start it with a space.")
    if thread_id and name in ("topic", "purpose", "rename"):
        refuse(f"/{name} works in the channel, not in a thread.")
    return handler(conv, mine, rest, thread_id)
