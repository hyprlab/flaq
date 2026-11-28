"""The web client's pages, and the bootstrap it starts from.

The client lives under /app (the public landing page at / is site.py, the
admin console at /admin is admin_pages.py). Every screen has a URL (a
conversation, a thread, Threads, Activity, Saved, the channel browser, the
people directory), and every one of them is the same shell: the server
renders it with everything the client needs to draw the first screen
embedded as JSON, then the client switches screens itself, fetching over
/api/v1 and listening on the socket. A reload lands where it was.
"""

from flask import Blueprint, current_app, jsonify, render_template, send_from_directory
from flask_login import current_user, login_required

from . import conversations, emoji, instance, push, unreads
from .commands import COMMANDS
from .messages import saved_ids
from .models import User, int_setting
from .realtime import presence_map
from .serialize import me_json, user_json

bp = Blueprint("main", __name__)


def bootstrap() -> dict:
    return {
        "me": me_json(current_user),
        "users": [user_json(u) for u in User.query.order_by(User.id).all()],
        "conversations": conversations.mine_json(current_user.id),
        "presence": presence_map(),
        "saved_ids": saved_ids(current_user.id),
        "thread_unreads": unreads.thread_unreads(current_user.id),
        "custom_emoji": emoji.custom_emoji_json(),
        "commands": [{"name": n, "usage": u, "description": d} for n, u, d in COMMANDS],
        "limits": {"upload_mb": int_setting("max_upload_mb", current_app.config["MAX_UPLOAD_MB"])},
        "push_key": push.public_key(),
        "server": instance.server_json(),
    }


@bp.get("/api/v1/bootstrap")
@login_required
def bootstrap_json():
    """The same start, for the native apps."""
    return jsonify(bootstrap())


def _shell():
    return render_template("app.html", boot=bootstrap())


@bp.route("/app")
@login_required
def index():
    return _shell()


@bp.route("/app/c/<int:conv_id>")
@bp.route("/app/c/<int:conv_id>/t/<int:thread_id>")
@bp.route("/app/c/<int:conv_id>/m/<int:message_id>")
@login_required
def conversation(conv_id, thread_id=None, message_id=None):
    return _shell()


@bp.route("/app/<any(threads,activity,saved,channels,people,search):view>")
@login_required
def view(view):
    return _shell()


@bp.get("/sw.js")
def service_worker():
    """At the root, so the worker's scope covers the whole site."""
    resp = send_from_directory(current_app.static_folder, "sw.js", mimetype="text/javascript")
    resp.headers["Cache-Control"] = "no-cache"
    resp.headers["Service-Worker-Allowed"] = "/"
    return resp


@bp.get("/manifest.webmanifest")
def manifest():
    from .templating import static_url

    name = current_app.config["APP_NAME"]
    return jsonify(
        name=name,
        short_name=name,
        start_url="/app",
        display="standalone",
        background_color="#F6F6F6",
        theme_color="#5F35F3",
        icons=[
            {"src": static_url(f"img/icon-{size}.png"), "sizes": f"{size}x{size}", "type": "image/png"}
            for size in (192, 512)
        ],
    )
