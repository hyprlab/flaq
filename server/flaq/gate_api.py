"""The gate (gate/, docs/CONNECT.md) and the server, on loopback.

The gate asks how the admin set up the listing, with the invite secret, and
a signed-in app's route secret by its token id, to check an admission proof.
Every such request carries the gate token, a random value in the data
directory that only processes on this machine can read; without it these
routes don't exist.

And the gate forwards the apps' requests, marked with the same token under
another header and the app's own address (GateFor): those count as HTTPS,
come from the app's address for throttling, and can never reach the routes
here, whatever headers the app sent.
"""

import hmac
import secrets
from pathlib import Path

from flask import Blueprint, abort, current_app, jsonify, request

from . import connect, hiding, serverkey
from .config import write_once
from .instance import server_name
from .models import ApiToken, db

TOKEN_FILE = "gate-token"
HEADER = "X-Flaq-Gate"
#: On a request the gate forwards for an app: the token, and the app's address.
PROXY_HEADER, FOR_HEADER = "X-Flaq-Gate-Proxy", "X-Flaq-Gate-For"
VIA_GATE = "flaq.via_gate"


def make_token(data_dir: Path) -> str:
    """The gate token, made at start-up so the gate finds it."""
    path = Path(data_dir) / TOKEN_FILE
    if path.exists():
        return path.read_text().strip()
    return write_once(path, secrets.token_urlsafe(32).encode()).decode().strip()


class GateFor:
    """WSGI middleware, outermost: a request the gate forwarded for an app."""

    def __init__(self, app, data_dir: Path):
        self.app, self.token = app, make_token(data_dir)

    def __call__(self, environ, start_response):
        proxy = environ.pop("HTTP_X_FLAQ_GATE_PROXY", "")
        sent_for = environ.pop("HTTP_X_FLAQ_GATE_FOR", "")
        if proxy:
            environ[VIA_GATE] = True  # never the gate itself, even with a wrong token
            if hmac.compare_digest(proxy, self.token):
                environ["wsgi.url_scheme"] = "https"
                environ["REMOTE_ADDR"] = sent_for or environ.get("REMOTE_ADDR", "")
        return self.app(environ, start_response)


bp = Blueprint("gate_api", __name__, url_prefix="/internal/gate")


def gate_token() -> str:
    return make_token(current_app.config["DATA_DIR"])


@bp.before_request
def only_the_gate():
    if request.environ.get(VIA_GATE) or not hmac.compare_digest(
        request.headers.get(HEADER, ""), gate_token()
    ):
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
        relay=hiding.setting(),
        claim=connect.name(),
        contact=connect.contact(),
    )


@bp.get("/device/<int:token_id>")
def device(token_id):
    """A signed-in app's route secret, while it and its person are active."""
    token = db.session.get(ApiToken, token_id)
    if token is None or not token.route_secret or not token.user.is_active:
        abort(404)
    return jsonify(route_secret=token.route_secret)
