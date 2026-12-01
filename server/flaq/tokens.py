"""Bearer tokens for the desktop and phone apps, and signing up from one.

An app signs in once with the account's email and password, or creates the
account when the server takes new ones, and keeps the token it gets back;
every later request sends it as ``Authorization: Bearer <token>``. The token
is shown only in that one answer; the server keeps its hash. An app's
settings list each signed-in device and can sign any of them out.
"""

import secrets

from flask import Blueprint, current_app, jsonify, request
from flask_login import current_user, login_required

from . import invites, moderation, passwords, people_status
from .account import checked_handle
from .auth import DEACTIVATED, THROTTLED, bearer_token, sign_up_problem
from .connect import b64e
from .i18n import _
from .keys import identity_json
from .models import ApiToken, User, db
from .models.base import iso
from .passwords import clean_auth
from .serialize import me_json
from .validation import EMAIL_TAKEN, clean_email, clean_name, json_body, refuse

bp = Blueprint("tokens", __name__, url_prefix="/api/v1/auth")


@bp.post("/token")
def create():
    data = json_body()
    email = str(data.get("email") or data.get("username") or "").strip()
    throttle = current_app.extensions["sign_in_throttle"]
    key = (request.remote_addr or "?", email.lower())
    if throttle.too_many(key):
        refuse(_(THROTTLED), 429)
    user = User.find(email) if email else None
    if user is None or not user.check_password(clean_auth(data.get("auth"))):
        throttle.record(key)
        refuse(_("Wrong email or password."), 401)
    if not user.is_active and not moderation.readmit(user, data.get("invite")):
        refuse(_(DEACTIVATED), 403)
    throttle.clear(key)
    return issue(user, data)


def issue(user: User, data: dict, expires_at=None):
    """A new token for this app, shown only in this answer, with the route
    secret it reaches the server by through Flaq Connect (docs/CONNECT.md).
    One made from a passport ends with it (docs/IDENTITY.md)."""
    token = "flaq_" + secrets.token_urlsafe(32)
    route = b64e(secrets.token_bytes(32))
    made = ApiToken(
        user_id=user.id,
        token_hash=ApiToken.digest(token),
        name=str(data.get("device") or "")[:120],
        route_secret=route,
        expires_at=expires_at,
    )
    db.session.add(made)
    db.session.commit()
    body = {"token": token, "user": me_json(user), "identity": identity_json(user)}
    extra = {"device_id": made.id, "route_secret": route, "expires_at": iso(expires_at)}
    return jsonify(body | extra), 201


@bp.post("/register")
def register():
    """{name, handle, email, auth, device, invite}: a new account, derived
    by the app as for signing in, and signed in at once. The first account
    is the admin's. Without a handle, one is made from the email address.
    An invite (invites.py) lets it in while sign-up is closed."""
    data = json_body()
    # One address can't make accounts, or try invites, without end (SIGN_UPS_PER_HOUR).
    throttle = current_app.extensions["sign_up_throttle"]
    key = (request.remote_addr or "?", "")
    if throttle.too_many(key):
        refuse(_(THROTTLED), 429)
    throttle.record(key)
    invite = invites.door(data.get("invite"))
    name, email = clean_name(data.get("name")), clean_email(data.get("email"))
    problem = sign_up_problem(name, email)
    if problem:
        refuse(problem, 409 if problem == _(EMAIL_TAKEN) else 400)
    handle = checked_handle(data["handle"]) if data.get("handle") else None
    first = User.query.count() == 0
    invites.count(invite)
    user = User.create(email, clean_auth(data.get("auth")), name=name, handle=handle, is_admin=first)
    people_status.publish_user(user)
    return issue(user, data)


@bp.get("/prelogin")
def prelogin():
    """The salt and cost to derive the sign-in secret with (docs/ENCRYPTION.md).
    Open to anyone: an address without an account gets a stable made-up salt."""
    return jsonify(passwords.prelogin(str(request.args.get("email") or "")))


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
    token = bearer_token()
    asking = ApiToken.digest(token) if token else None  # the app asking, so it can mark itself
    return jsonify(
        tokens=[
            {
                "id": t.id,
                "name": t.name,
                "created_at": iso(t.created_at),
                "last_used_at": iso(t.last_used_at),
                "current": t.token_hash == asking,
            }
            for t in rows
        ]
    )


@bp.delete("/tokens/<int:token_id>")
@login_required
def revoke(token_id):
    ApiToken.query.filter_by(id=token_id, user_id=current_user.id).delete()
    db.session.commit()
    return jsonify(ok=True)
