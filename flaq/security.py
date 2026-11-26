"""What guards every request: the session CSRF token, the admin check, and
the response headers."""

import secrets
from functools import wraps

from flask import Flask, abort, current_app, request, session
from flask_login import current_user, login_required

from .errors import json_error


def csrf_token() -> str:
    """The session's token. Forms post it as a hidden _csrf field; the JSON
    API sends it as X-CSRF."""
    if "_csrf" not in session:
        session["_csrf"] = secrets.token_hex(16)
    return session["_csrf"]


# Routes a request with no session may POST to: the native apps' sign-in.
CSRF_EXEMPT = {"tokens.create"}


def check_csrf():
    if request.method not in ("POST", "PUT", "PATCH", "DELETE"):
        return None
    # A bearer token is sent by the app itself, never attached by a browser
    # to a forged request, so it needs no CSRF token beside it.
    if request.headers.get("Authorization", "").startswith("Bearer ") or request.endpoint in CSRF_EXEMPT:
        return None
    sent = request.headers.get("X-CSRF") or request.form.get("_csrf") or ""
    expected = session.get("_csrf", "")
    if not expected or not secrets.compare_digest(sent, expected):
        return json_error("Your session expired. Reload the page and try again.", 400)
    return None


def headers(resp):
    # Dynamic pages must never be replayed from the browser cache: a stale
    # page briefly shows records the user has since changed or deleted.
    if resp.mimetype == "text/html":
        resp.headers["Cache-Control"] = "no-store"
    resp.headers.setdefault("X-Content-Type-Options", "nosniff")
    resp.headers.setdefault("X-Frame-Options", "DENY")
    resp.headers.setdefault("Referrer-Policy", "same-origin")
    resp.headers.setdefault("Permissions-Policy", "camera=(), microphone=(self), geolocation=()")
    if current_app.config["SESSION_COOKIE_SECURE"]:
        resp.headers.setdefault("Strict-Transport-Security", "max-age=31536000")
    return resp


def admin_required(view):
    """Signed in (a JSON 401 otherwise) and an admin (403), checked before
    the view looks anything up."""

    @wraps(view)
    @login_required
    def guarded(*args, **kwargs):
        if not current_user.is_admin:
            abort(403)
        return view(*args, **kwargs)

    return guarded


def init_app(app: Flask) -> None:
    app.before_request(check_csrf)
    app.after_request(headers)
