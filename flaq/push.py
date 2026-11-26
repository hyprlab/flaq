"""Web Push: notifications in browsers where Flaq isn't open.

The VAPID key pair is made once and kept in the data directory beside the
master key, as ``.vapid_key`` (PEM). Browsers subscribe with its public half;
``notify.py`` decides who hears of a message, and ``deliver()`` sends off the
request path, forgetting subscriptions the push service says are gone.
"""

import base64
import logging
import threading
from pathlib import Path
from urllib.parse import urlparse

import pywebpush
import requests
from flask import Blueprint, current_app, jsonify
from flask_login import current_user, login_required

from .models import PushSubscription, db
from .validation import json_body, refuse

log = logging.getLogger(__name__)
bp = Blueprint("push", __name__, url_prefix="/api/v1")

KEY_FILE = ".vapid_key"
GONE = (404, 410)
TTL = 60 * 60 * 12  # a notification older than half a day isn't worth showing


def _key_path() -> Path:
    return Path(current_app.config["DATA_DIR"]) / KEY_FILE


def _make_key(path: Path) -> None:
    from cryptography.hazmat.primitives import serialization
    from cryptography.hazmat.primitives.asymmetric import ec

    key = ec.generate_private_key(ec.SECP256R1())
    pem = key.private_bytes(
        serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()
    )
    from .config import write_once

    write_once(path, pem)


def _public_from(path: Path) -> str:
    from cryptography.hazmat.primitives import serialization

    key = serialization.load_pem_private_key(path.read_bytes(), password=None)
    raw = key.public_key().public_bytes(
        serialization.Encoding.X962, serialization.PublicFormat.UncompressedPoint
    )
    return base64.urlsafe_b64encode(raw).decode().rstrip("=")


def public_key() -> str | None:
    """The VAPID public key a browser subscribes with, or None without push."""
    cached = current_app.extensions.get("vapid_public")
    if cached is not None:
        return cached or None
    path = _key_path()
    try:
        if not path.exists():
            _make_key(path)
        key = _public_from(path)
    except (OSError, ValueError):
        log.exception("Web Push is off: the VAPID key can't be read or made at %s", path)
        key = ""
    current_app.extensions["vapid_public"] = key
    return key or None


def subscription_info(sub: PushSubscription) -> dict:
    return {"endpoint": sub.endpoint, "keys": {"p256dh": sub.p256dh, "auth": sub.auth}}


def _subscription(data: dict) -> tuple[str, str, str]:
    endpoint = data.get("endpoint")
    keys = data.get("keys") if isinstance(data.get("keys"), dict) else {}
    p256dh, auth = keys.get("p256dh"), keys.get("auth")
    if not isinstance(endpoint, str) or urlparse(endpoint).scheme != "https" or len(endpoint) > 1000:
        refuse("That isn't a push subscription this browser can use.")
    if not isinstance(p256dh, str) or not isinstance(auth, str) or len(p256dh) > 200 or len(auth) > 100:
        refuse("The push subscription is missing its keys.")
    return endpoint, p256dh, auth


@bp.post("/push/subscription")
@login_required
def subscribe():
    if public_key() is None:
        refuse("Notifications while Flaq is closed aren't available on this server.", 503)
    endpoint, p256dh, auth = _subscription(json_body())
    sub = PushSubscription.query.filter_by(endpoint=endpoint).first()
    if sub is None:
        sub = PushSubscription(endpoint=endpoint)
        db.session.add(sub)
    sub.user_id, sub.p256dh, sub.auth = current_user.id, p256dh, auth
    db.session.commit()
    return jsonify(ok=True)


@bp.delete("/push/subscription")
@login_required
def unsubscribe():
    endpoint = json_body().get("endpoint")
    PushSubscription.query.filter_by(endpoint=endpoint, user_id=current_user.id).delete()
    db.session.commit()
    return jsonify(ok=True)


def spawn(fn, *args) -> None:
    """Run fn in the background: a thread, or a greenlet under gevent."""
    threading.Thread(target=fn, args=args, daemon=True, name="flaq-push").start()


def deliver(deliveries: list[tuple[int, dict, str]]) -> None:
    """Send each (subscription id, subscription info, JSON payload), off the
    request path."""
    if not deliveries:
        return
    app = current_app._get_current_object()
    spawn(_send_all, app, str(_key_path()), deliveries)


def _send_all(app, key_path: str, deliveries) -> None:
    claims = {"sub": app.config["VAPID_SUBJECT"]}
    gone = []
    for sub_id, info, payload in deliveries:
        try:
            pywebpush.webpush(info, payload, vapid_private_key=key_path, vapid_claims=dict(claims), ttl=TTL)
        except pywebpush.WebPushException as err:
            status = getattr(err.response, "status_code", None)
            if status in GONE:
                gone.append(sub_id)
            else:
                log.warning("push to %s failed: %s", urlparse(info["endpoint"]).netloc, status or err)
        except requests.RequestException as err:
            log.warning("push to %s failed: %s", urlparse(info["endpoint"]).netloc, type(err).__name__)
        except Exception:
            log.exception("push to %s failed", urlparse(info["endpoint"]).netloc)
    if gone:
        with app.app_context():
            PushSubscription.query.filter(PushSubscription.id.in_(gone)).delete()
            db.session.commit()
            db.session.remove()
