"""GET /api/v1/bootstrap: everything an app needs to draw its first screen,
in one answer (docs/API.md, "Starting up")."""

from flask import Blueprint, current_app, jsonify
from flask_login import current_user, login_required

from . import (
    automod,
    bots,
    call_state,
    community,
    conversations,
    emoji,
    gifs,
    instance,
    layout,
    permissions,
    roles,
    soundboard,
    stickers,
    unreads,
    voice_channels,
)
from .commands import listed as listed_commands
from .messages import saved_ids
from .models import User, int_setting
from .realtime import presence_map
from .serialize import me_json, user_json

bp = Blueprint("bootstrap", __name__)


def bootstrap() -> dict:
    return {
        "me": me_json(current_user),
        "users": [user_json(u) for u in User.query.order_by(User.id).all()],
        "conversations": conversations.mine_json(current_user.id),
        "categories": layout.categories_json(),
        "roles": roles.roles_json(),
        "permissions": permissions.server(current_user),
        "presence": presence_map(),
        "saved_ids": saved_ids(current_user.id),
        "thread_unreads": unreads.thread_unreads(current_user.id),
        "custom_emoji": emoji.custom_emoji_json(),
        "stickers": stickers.stickers_json(),
        "soundboard": soundboard.sounds_json(),
        "commands": listed_commands(),
        "limits": {
            "upload_mb": int_setting("max_upload_mb", current_app.config["MAX_UPLOAD_MB"]),
            "voice_kbps": voice_channels.max_bitrate(),
            **voice_channels.stream_limits(),
        },
        "server": instance.server_json(),
        "features": {"gifs": gifs.on(), "calls": current_app.config["CALLS"]},
        "calls": call_state.calls_json(current_user.id),
        "community": community.settings(),
        "automod": automod.rules_json(),
        "app_commands": bots.commands_json(),
    }


@bp.get("/api/v1/bootstrap")
@login_required
def bootstrap_json():
    return jsonify(bootstrap())
