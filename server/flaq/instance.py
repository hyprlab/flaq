"""What the server says about itself: its name and icon, set in the admin
console and shown by the apps (the desktop app's server rail lists each
server by them), its id (serverkey.py), whether it takes new accounts, and
its version, which an older app takes as a reason to update.
`/.well-known/flaq` is how an app tells a server from a Flaq Connect
(docs/CONNECT.md). The name defaults to APP_NAME; the icon is a square WebP
beside the uploaded files, so a backup of those keeps it."""

from pathlib import Path

from flask import Blueprint, Response, abort, current_app, jsonify, request, url_for

from . import events, home, joining, mail, serverkey
from .auth import registration_open
from .i18n import _, ngettext
from .models import get_setting, int_setting, set_setting
from .people import uploaded_image
from .security import admin_required
from .validation import json_body, refuse

bp = Blueprint("instance", __name__)

MAX_SERVER_NAME = 60


def _icon_path() -> Path:
    return Path(current_app.config["FILES_DIR"]) / "server-icon.webp"


def server_name() -> str:
    return get_setting("server_name") or current_app.config["APP_NAME"]


def server_json() -> dict:
    from . import __version__  # set after the blueprints are imported

    version = int_setting("server_icon_version", 0)
    icon = url_for("instance.icon", v=version) if _icon_path().exists() else None
    return {
        "name": server_name(),
        "icon_url": icon,
        "id": serverkey.server_id(),
        "registration": "open" if registration_open() else "closed",
        # Accounts across servers (docs/IDENTITY.md): this server as a home,
        # and the homes it takes accounts from.
        "home": home.home_json(),
        "accounts_from": joining.accepts_json(),
        # Whether "Forgot your password?" emails a link (forgot.py).
        "email_resets": mail.offers_resets(),
        # Flaq's version here: an app older than it offers to update.
        "version": __version__,
    }


@bp.get("/api/v1/server")
def server():
    """Public, so an app can show which server it's about to sign in to."""
    return jsonify(server=server_json())


@bp.get("/.well-known/flaq")
def well_known():
    """What this address is: a Messaging Server (a Connect answers "connect")."""
    return jsonify(kind="server", **server_json())


@bp.get("/api/v1/server/icon")
def icon():
    path = _icon_path()
    if not path.exists():
        abort(404)
    resp = Response(path.read_bytes(), mimetype="image/webp")
    resp.headers["Cache-Control"] = "public, max-age=31536000, immutable"  # the URL changes with it
    return resp


@bp.post("/admin/server/name")
@admin_required
def rename():
    name = " ".join(str(json_body().get("name") or "").split())
    if not name:
        refuse(_("Give the server a name."))
    if len(name) > MAX_SERVER_NAME:
        refuse(
            ngettext(
                "A server name has at most %(n)s character.",
                "A server name has at most %(n)s characters.",
                MAX_SERVER_NAME,
            )
            % {"n": MAX_SERVER_NAME}
        )
    set_setting("server_name", name)
    return _changed()


@bp.route("/admin/server/icon", methods=["POST", "DELETE"])
@admin_required
def set_icon():
    path = _icon_path()
    if request.method == "DELETE":
        path.unlink(missing_ok=True)
    else:
        image = uploaded_image()
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(image)
    set_setting("server_icon_version", str(int_setting("server_icon_version", 0) + 1))
    return _changed()


def _changed():
    """Every app hears the server's new name or icon (server.updated)."""
    data = server_json()
    events.publish(None, {"type": "server.updated", "server": data})
    return jsonify(server=data)
