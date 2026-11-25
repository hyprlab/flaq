"""Bearer tokens for the desktop and phone apps.

An app signs in once with the account's email and password and keeps the
token it gets back; every later request sends it as ``Authorization: Bearer
<token>``. The token is shown only in that one answer; the server keeps its
hash. Settings lists each signed-in device and can sign any of them out.
"""

import secrets

from flask import Blueprint, current_app, jsonify, request
from flask_login import current_user, login_required

from .auth import DEACTIVATED, THROTTLED, bearer_token
from .models import ApiToken, User, db
from .models.base import iso
from .serialize import me_json
from .validation import json_body, refuse

bp = Blueprint("tokens", __name__, url_prefix="/api/v1/auth")


@bp.post("/token")
def create():
    data = json_body()
    email = str(data.get("email") or data.get("username") or "").strip()
    throttle = current_app.extensions["sign_in_throttle"]
    key = (request.remote_addr or "?", email.lower())
    if throttle.too_many(key):
        refuse(THROTTLED, 429)
    user = User.find(email) if email else None
    if user is None or not user.check_password(str(data.get("password") or "")):
        throttle.record(key)
        refuse("Wrong email or password.", 401)
    if not user.is_active:
        refuse(DEACTIVATED, 403)
    throttle.clear(key)
    token = "tack_" + secrets.token_urlsafe(32)
    db.session.add(
        ApiToken(user_id=user.id, token_hash=ApiToken.digest(token), name=str(data.get("device") or "")[:120])
    )
    db.session.commit()
    return jsonify(token=token, user=me_json(user)), 201


@bp.delete("/token")
@login_required
def revoke_current():
    """Sign this app out: the token it sent stops working."""
    token = bearer_token()
    if token:
        ApiToken.query.filter_by(token_hash=ApiToken.digest(token)).delete()
        db.session.commit()
    return jsonify(ok=True)


@bp.get("/tokens")
@login_required
def listing():
    rows = ApiToken.query.filter_by(user_id=current_user.id).order_by(ApiToken.created_at.desc())
    return jsonify(
        tokens=[
            {"id": t.id, "name": t.name, "created_at": iso(t.created_at), "last_used_at": iso(t.last_used_at)}
            for t in rows
        ]
    )


@bp.delete("/tokens/<int:token_id>")
@login_required
def revoke(token_id):
    ApiToken.query.filter_by(id=token_id, user_id=current_user.id).delete()
    db.session.commit()
    return jsonify(ok=True)
