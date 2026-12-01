"""Bot accounts and their slash commands (docs/BOTS.md, docs/API.md#bots).

Someone with Manage Server makes a bot in Server settings > Integrations: a
member like any other, with a name, a picture and roles, that signs in with
the token shown once. Its program (bots/flaqbot.py) makes its own identity,
so it reads only the channels its roles let it see and encryption holds as
for anyone. It registers slash commands here; the apps offer them, and an
invocation is a sealed message the bot reads and answers.
"""

import json
import re
import secrets

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import audit, events, moderation, people_status, permissions
from .account import checked_handle
from .i18n import _
from .models import ApiToken, BotCommand, User, db
from .serialize import user_json
from .validation import clean_name, json_body, refuse

bp = Blueprint("bots", __name__, url_prefix="/api/v1")

NAME_RE = re.compile(r"^[a-z0-9_-]{1,32}$")
OPTION_TYPES = ("string", "integer", "boolean", "user", "channel")
MAX_COMMANDS = 50


def _manager() -> None:
    if not permissions.can(current_user, None, "manage_server"):
        refuse(_("You need Manage Server to do that."), 403)


def _bot(bot_id: int) -> User:
    bot = db.session.get(User, bot_id)
    if bot is None or not bot.is_bot:
        refuse(_("That bot is not on this server."), 404)
    return bot


def _token(bot: User) -> str:
    """A new token for the bot, every other one ended."""
    ApiToken.query.filter_by(user_id=bot.id).delete()
    token = "flaq_bot_" + secrets.token_urlsafe(32)
    db.session.add(ApiToken(user_id=bot.id, token_hash=ApiToken.digest(token), name="bot"))
    return token


def command_json(c: BotCommand) -> dict:
    return {
        "id": c.id,
        "bot_id": c.bot_id,
        "name": c.name,
        "description": c.description,
        "options": json.loads(c.options or "[]"),
    }


def commands_json() -> list[dict]:
    live = {u for (u,) in db.session.query(User.id).filter(User.is_bot.is_(True), User.is_active.is_(True))}
    return [command_json(c) for c in BotCommand.query.order_by(BotCommand.name) if c.bot_id in live]


@bp.get("/bots")
@login_required
def listing():
    bots = User.query.filter_by(is_bot=True, is_active=True).order_by(User.id)
    return jsonify(bots=[user_json(b) for b in bots])


@bp.post("/bots")
@login_required
def create():
    """{name, handle}: a new bot, and its token, shown only now."""
    _manager()
    data = json_body()
    name = clean_name(data.get("name"))
    if not name:
        refuse(_("Name the bot."))
    handle = checked_handle(data.get("handle") or name.lower().replace(" ", "-"))
    bot = User(
        username=f"{handle}@bot", handle=handle, name=name, is_bot=True, password_hash="!", kdf_salt=""
    )
    db.session.add(bot)
    db.session.flush()
    token = _token(bot)
    audit.record("bot.create", "user", bot.id, name=name)
    db.session.commit()
    from .channels import join_default_channels

    join_default_channels(bot)
    people_status.publish_user(bot)
    return jsonify(bot=user_json(bot), token=token), 201


@bp.post("/bots/<int:bot_id>/token")
@login_required
def new_token(bot_id):
    """A new token; the old one stops working."""
    _manager()
    token = _token(_bot(bot_id))
    audit.record("bot.token", "user", bot_id)
    db.session.commit()
    return jsonify(token=token)


@bp.delete("/bots/<int:bot_id>")
@login_required
def remove(bot_id):
    _manager()
    bot = _bot(bot_id)
    bot.is_active = False
    BotCommand.query.filter_by(bot_id=bot.id).delete()
    audit.record("bot.delete", "user", bot.id, name=bot.name)
    moderation.remove(bot)
    events.publish(None, {"type": "commands.changed"})
    return jsonify(ok=True)


def _option(raw) -> dict:
    o = raw if isinstance(raw, dict) else {}
    name = str(o.get("name") or "").strip().lower()
    if not NAME_RE.match(name) or o.get("type", "string") not in OPTION_TYPES:
        refuse(_("Each option needs a name and a type: string, integer, boolean, user or channel."))
    return {
        "name": name,
        "description": str(o.get("description") or "")[:100],
        "type": o.get("type", "string"),
        "required": bool(o.get("required")),
    }


@bp.put("/bots/@me/commands")
@login_required
def register_commands():
    """[{name, description, options}]: the calling bot's commands, all of them."""
    if not current_user.is_bot:
        refuse(_("Only a bot registers commands."), 403)
    raw = json_body().get("commands")
    if not isinstance(raw, list) or len(raw) > MAX_COMMANDS:
        refuse(_("Send a list of up to %(n)d commands.") % {"n": MAX_COMMANDS})
    BotCommand.query.filter_by(bot_id=current_user.id).delete()
    for c in raw:
        name = str((c or {}).get("name") or "").strip().lower()
        if not NAME_RE.match(name):
            refuse(_("A command's name is lower-case letters, numbers, dashes and underscores."))
        options = [_option(o) for o in (c.get("options") or [])[:25]]
        db.session.add(
            BotCommand(
                bot_id=current_user.id,
                name=name,
                description=str(c.get("description") or "")[:100],
                options=json.dumps(options),
            )
        )
    db.session.commit()
    events.publish(None, {"type": "commands.changed"})
    return jsonify(commands=[command_json(c) for c in BotCommand.query.filter_by(bot_id=current_user.id)])


@bp.get("/app-commands")
@login_required
def app_commands():
    return jsonify(commands=commands_json())
