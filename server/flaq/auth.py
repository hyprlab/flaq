"""Sign in, sign up, sign out, and who is signed in.

Usernames are email addresses: validated and lowercased at registration. The
sign-in field is deliberately ``type=text`` so an account created before that
rule (an app that started with plain usernames) can still sign in.
"""

import threading
import time

from flask import Blueprint, Flask, current_app, flash, jsonify, redirect, render_template, request, url_for
from flask_login import LoginManager, current_user, login_required, login_user, logout_user

from . import people_status, turnstile
from .errors import json_error, wants_json
from .models import ApiToken, User, db, get_setting, utcnow
from .passwords import clean_auth
from .validation import clean_email, clean_name, email_problem, json_body

bp = Blueprint("auth", __name__)

MAX_FAILURES = 8
FAILURE_WINDOW = 15 * 60
THROTTLED = "Too many attempts. Wait a few minutes and try again."
CHALLENGE_FAILED = "The check that you're a person didn't go through. Try again."
DEACTIVATED = "This account has been deactivated. Ask an admin of this server to reactivate it."


class Throttle:
    """Failed sign-ins per (address, account) in a sliding window, per web
    worker. With several workers an attacker gets the limit once per worker,
    which still turns a guessing attack from millions of tries to dozens."""

    def __init__(self):
        self._failures: dict[tuple[str, str], list[float]] = {}
        self._lock = threading.Lock()

    def too_many(self, key: tuple[str, str]) -> bool:
        now = time.monotonic()
        with self._lock:
            stamps = [t for t in self._failures.get(key, []) if now - t < FAILURE_WINDOW]
            self._failures[key] = stamps
            return len(stamps) >= MAX_FAILURES

    def record(self, key: tuple[str, str]) -> None:
        with self._lock:
            self._failures.setdefault(key, []).append(time.monotonic())

    def clear(self, key: tuple[str, str]) -> None:
        with self._lock:
            self._failures.pop(key, None)


def init_app(app: Flask) -> None:
    app.extensions["sign_in_throttle"] = Throttle()
    login_manager = LoginManager(app)
    login_manager.user_loader(load_user)
    login_manager.request_loader(load_from_token)
    login_manager.unauthorized_handler(unauthorized)


def load_user(user_id):
    # "7.<password stamp>" (User.get_id): a sign-in from before the
    # password changed is no longer anyone's.
    raw_id, _, stamp = str(user_id).partition(".")
    try:
        user = db.session.get(User, int(raw_id))
    except ValueError:
        return None
    if user is None or not user.is_active:
        return None
    return user if stamp and user.password_stamp == stamp else None


def bearer_token() -> str | None:
    """The token a native app sends: an Authorization header, or for the
    socket (which some platforms can't give headers) ?token=."""
    header = request.headers.get("Authorization", "")
    if header.startswith("Bearer "):
        return header[7:].strip() or None
    if request.path == "/api/v1/ws":
        return request.args.get("token") or None
    return None


def load_from_token(req):
    token = bearer_token()
    if not token:
        return None
    row = ApiToken.query.filter_by(token_hash=ApiToken.digest(token)).first()
    if row is None or not row.user.is_active:
        return None
    now = utcnow()
    if row.last_used_at is None or (now - row.last_used_at).total_seconds() > 300:
        row.last_used_at = now
        db.session.commit()
    return row.user


def unauthorized():
    if wants_json():
        return json_error("You are signed out. Reload the page to sign in again.", 401)
    return redirect(url_for("auth.login", next=request.full_path.rstrip("?")))


def registration_open() -> bool:
    """The admin-panel toggle wins; ALLOW_REGISTRATION is only the default."""
    stored = get_setting("registration_open")
    if stored is not None:
        return stored == "1"
    return current_app.config["ALLOW_REGISTRATION"]


def safe_next(dest: str | None) -> str:
    """Only same-site paths: an absolute or protocol-relative "next" would turn
    the sign-in form into an open redirect."""
    if dest and dest.startswith("/") and not dest.startswith("//") and "\\" not in dest:
        return dest
    return url_for("main.index")


def _refused(message: str, status: int):
    return jsonify(error=message), status


NO_SCRIPT = "Flaq needs JavaScript to keep your messages encrypted. Turn it on and reload the page."


def _no_script(template: str):
    """A plain form post means the page's script didn't run (JavaScript is
    off, or failed to load), so the password was never turned into the
    sign-in secret. Say so on the page rather than as JSON."""
    flash(NO_SCRIPT, "error")
    return render_template(template), 400


def _signed_in(user: User, remember: bool):
    from .keys import identity_json

    login_user(user, remember=remember)
    return jsonify(
        ok=True, redirect=safe_next(request.args.get("next")), user_id=user.id, identity=identity_json(user)
    )


@bp.route("/login", methods=["GET", "POST"])
def login():
    """The page derives the sign-in secret from the password (docs/ENCRYPTION.md)
    and posts {username, auth, remember}; the answer carries the key backup
    the page then opens with the same password."""
    if request.method != "POST":
        return (
            redirect(url_for("main.index"))
            if current_user.is_authenticated
            else render_template("auth/login.html")
        )
    if not request.is_json:
        return _no_script("auth/login.html")
    data = json_body()
    username = str(data.get("username") or "").strip()
    throttle = current_app.extensions["sign_in_throttle"]
    key = (request.remote_addr or "?", username.lower())
    if throttle.too_many(key):
        return _refused(THROTTLED, 429)
    if not turnstile.verify_form():
        return _refused(CHALLENGE_FAILED, 400)
    user = User.find(username)
    if user is None or not user.check_password(clean_auth(data.get("auth"))):
        throttle.record(key)
        return _refused("Wrong email or password.", 401)
    throttle.clear(key)
    # Said only to someone who knows the password, so it reveals nothing.
    if not user.is_active:
        return _refused(DEACTIVATED, 403)
    return _signed_in(user, bool(data.get("remember")))


def _sign_up_problem(name: str | None, username: str) -> str | None:
    if name is None:
        return "Enter your full name."
    problem = email_problem(username)
    if problem:
        return problem
    if User.find(username):
        return "An account with that email already exists."
    return None


@bp.route("/register", methods=["GET", "POST"])
def register():
    """Like sign-in: the page checks the password and posts {name, username,
    auth}, then makes the new account's keys."""
    if current_user.is_authenticated:
        return redirect(url_for("main.index"))
    if not registration_open():
        if request.method == "POST":
            return _refused("Registration is closed on this server.", 403)
        flash("Registration is closed on this server.", "error")
        return redirect(url_for("auth.login"))
    if request.method != "POST":
        return render_template("auth/register.html")
    if not request.is_json:
        return _no_script("auth/register.html")
    data = json_body()
    if not turnstile.verify_form():
        return _refused(CHALLENGE_FAILED, 400)
    name, username = clean_name(data.get("name")), clean_email(data.get("username"))
    problem = _sign_up_problem(name, username)
    if problem:
        return _refused(problem, 400)
    auth = clean_auth(data.get("auth"))
    # The first account on a fresh instance becomes the admin.
    user = User.create(username, auth, name=name, is_admin=User.query.count() == 0)
    people_status.publish_user(user)
    return _signed_in(user, True)


@bp.route("/logout", methods=["POST"])
@login_required
def logout():
    logout_user()
    return redirect(url_for("auth.login"))
