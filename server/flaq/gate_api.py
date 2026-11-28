"""What the gate (gate/, docs/CONNECT.md) asks the server, on loopback: how
the admin set up the listing, with the invite secret, and a signed-in app's
route secret by its token id, to check an admission proof. Every request
carries the gate token, a random value in the data directory that only
processes on this machine can read; without it these routes don't exist.
"""

import hmac
import secrets
from pathlib import Path

from flask import Blueprint, abort, current_app, jsonify, request

from . import connect, serverkey
from .config import write_once
from .instance import server_name
from .models import ApiToken, db

TOKEN_FILE = "gate-token"
HEADER = "X-Flaq-Gate"

bp = Blueprint("gate_api", __name__, url_prefix="/internal/gate")


def gate_token() -> str:
    path = Path(current_app.config["DATA_DIR"]) / TOKEN_FILE
    if path.exists():
        return path.read_text().strip()
    return write_once(path, secrets.token_urlsafe(32).encode()).decode().strip()


@bp.before_request
def only_the_gate():
    if not hmac.compare_digest(request.headers.get(HEADER, ""), gate_token()):
        abort(404)


@bp.get("/state")
def state():
    public = current_app.config.get("PUBLIC_URL") or ""
    return jsonify(
        on=connect.listed(),
        id=serverkey.server_id(),
        name=server_name(),
        access=connect.access(),
        hosts=connect.hosts(),
        https=public if public.startswith("https://") else None,
        invite_secret=connect.invite_secret(),
        invite_epoch=connect.invite_epoch(),
    )


@bp.get("/device/<int:token_id>")
def device(token_id):
    """A signed-in app's route secret, while it and its person are active."""
    token = db.session.get(ApiToken, token_id)
    if token is None or not token.route_secret or not token.user.is_active:
        abort(404)
    return jsonify(route_secret=token.route_secret)
