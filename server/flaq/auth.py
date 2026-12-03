"""Who is signed in: the apps by bearer token (tokens.py), and the admin
console by session cookie, from its own sign-in page at /admin/login. Chat
happens only in the apps, so only admins sign in in a browser.

Usernames are email addresses: validated and lowercased at registration. The
sign-in field is deliberately ``type=text`` so an account created before that
rule (an app that started with plain usernames) can still sign in.
"""

import threading
import time

from flask import Blueprint, Flask, current_app, flash, jsonify, redirect, render_template, request, url_for
from flask_login import LoginManager, current_user, login_required, login_user, logout_user
from itsdangerous import BadSignature, URLSafeTimedSerializer

from . import turnstile
from .errors import json_error, wants_json
from .i18n import N_, _
from .models import ApiToken, User, db, get_setting, utcnow
from .passwords import clean_auth
from .validation import EMAIL_TAKEN, email_problem, json_body

bp = Blueprint("auth", __name__)

MAX_FAILURES = 8
FAILURE_WINDOW = 15 * 60
THROTTLED = N_("Too many attempts. Wait a few minutes and try again.")
CHALLENGE_FAILED = N_("The check that you are a person did not go through. Try again.")
DEACTIVATED = N_("This account has been deactivated. Ask an admin of this server to reactivate it.")
NOT_ADMIN = N_("This sign-in is for the server's admins. For your messages, use the Flaq app.")


class Throttle:
    """Failed sign-ins per (address, account) in a sliding window, per web
    worker. With several workers an attacker gets the limit once per worker,
    which still turns a guessing attack from millions of tries to dozens.
    Sign-ups from one address are counted the same way, with their own limit."""

    def __init__(self, limit: int = MAX_FAILURES, window: float = FAILURE_WINDOW):
        self.limit, self.window = limit, window
        self._failures: dict[tuple[str, str], list[float]] = {}
        self._lock = threading.Lock()

    def too_many(self, key: tuple[str, str]) -> bool:
        now = time.monotonic()
        with self._lock:
            stamps = [t for t in self._failures.get(key, []) if now - t < self.window]
            self._failures[key] = stamps
            return len(stamps) >= self.limit

    def record(self, key: tuple[str, str]) -> None:
        with self._lock:
            self._failures.setdefault(key, []).append(time.monotonic())

    def clear(self, key: tuple[str, str]) -> None:
        with self._lock:
            self._failures.pop(key, None)


def init_app(app: Flask) -> None:
    app.extensions["sign_in_throttle"] = Throttle()
    app.extensions["sign_up_throttle"] = Throttle(app.config["SIGN_UPS_PER_HOUR"], 3600)
    login_manager = LoginManager(app)
    login_manager.user_loader(load_user)
    login_manager.request_loader(load_from_token)
    login_manager.unauthorized_handler(unauthorized)


def load_user(user_id):
    # "7.<password stamp>" (User.get_id): a sign-in from before the
    # password changed is no longer anyone's.
    raw_id, _dot, stamp = str(user_id).partition(".")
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
    now = utcnow()
    if row is None or not row.user.is_active or (row.expires_at is not None and row.expires_at <= now):
        return None
    if row.last_used_at is None or (now - row.last_used_at).total_seconds() > 300:
        row.last_used_at = now
        db.session.commit()
    return row.user


def unauthorized():
    if wants_json():
        return json_error(_("You are signed out. Sign in again."), 401)
    return redirect(url_for("auth.login", next=request.full_path.rstrip("?")))


def registration_open() -> bool:
    """The admin-panel toggle wins; ALLOW_REGISTRATION is only the default."""
    stored = get_setting("registration_open")
    if stored is not None:
        return stored == "1"
    return current_app.config["ALLOW_REGISTRATION"]


def sign_up_problem(name: str | None, username: str) -> str | None:
    """What stops a new account with this name and address, worded for a person."""
    if name is None:
        return _("Enter your full name.")
    problem = email_problem(username)
    if problem:
        return problem
    if User.find(username):
        return _(EMAIL_TAKEN)
    return None


def safe_next(dest: str | None) -> str:
    """Only same-site paths: an absolute or protocol-relative "next" would turn
    the sign-in form into an open redirect."""
    if dest and dest.startswith("/") and not dest.startswith("//") and "\\" not in dest:
        return dest
    return url_for("admin_pages.overview")


def _refused(message: str, status: int):
    return jsonify(error=message), status


NO_SCRIPT = N_(
    "Flaq needs JavaScript to sign in without sending your password. Turn it on and reload the page."
)


@bp.route("/admin/login", methods=["GET", "POST"])
def login():
    """The page derives the sign-in secret from the password (docs/ENCRYPTION.md)
    and posts {username, auth, remember}."""
    if request.method != "POST":
        if current_user.is_authenticated and current_user.is_admin:
            return redirect(safe_next(request.args.get("next")))
        return render_template("auth/login.html")
    if not request.is_json:
        flash(_(NO_SCRIPT), "error")
        return render_template("auth/login.html"), 400
    data = json_body()
    username = str(data.get("username") or "").strip()
    throttle = current_app.extensions["sign_in_throttle"]
    key = (request.remote_addr or "?", username.lower())
    if throttle.too_many(key):
        return _refused(_(THROTTLED), 429)
    if not turnstile.verify_form():
        return _refused(_(CHALLENGE_FAILED), 400)
    user = User.find(username)
    if user is None or not user.check_password(clean_auth(data.get("auth"))):
        throttle.record(key)
        return _refused(_("Wrong email or password."), 401)
    throttle.clear(key)
    # Said only to someone who knows the password, so it reveals nothing.
    if not user.is_active:
        return _refused(_(DEACTIVATED), 403)
    if not user.is_admin:
        return _refused(_(NOT_ADMIN), 403)
    login_user(user, remember=bool(data.get("remember")))
    return jsonify(ok=True, redirect=safe_next(request.args.get("next")))


@bp.route("/admin/logout", methods=["POST"])
@login_required
def logout():
    logout_user()
    return redirect(url_for("auth.login"))


def _console_codes() -> URLSafeTimedSerializer:
    return URLSafeTimedSerializer(current_app.config["SECRET_KEY"], salt="flaq/console")


CONSOLE_CODE_SECONDS = 60


# The console pages an app's link may open at; Security has the one
# setting that needs a browser (Turnstile's widget).
CONSOLE_PAGES = ("overview", "security")


@bp.post("/api/v1/admin/session")
@login_required
def console_session():
    """For an admin's app: a link that signs the browser in to the admin
    console, good for a minute, so the app can open it already signed in."""
    if not current_user.is_admin:
        return _refused(_("Only admins can open the admin console."), 403)
    page = (request.get_json(silent=True) or {}).get("page")
    claim = {"u": current_user.id, "s": current_user.password_stamp}
    if page in CONSOLE_PAGES:
        claim["p"] = page
    code = _console_codes().dumps(claim)
    return jsonify(url=url_for("auth.enter", code=code, _external=True))


@bp.get("/admin/enter")
def enter():
    try:
        claim = _console_codes().loads(request.args.get("code", ""), max_age=CONSOLE_CODE_SECONDS)
    except BadSignature:
        flash(
            _("That link has expired. Open the admin console from the app again, or sign in here."), "error"
        )
        return redirect(url_for("auth.login"))
    user = db.session.get(User, int(claim.get("u", 0)))
    if user is None or not user.is_active or not user.is_admin or user.password_stamp != claim.get("s"):
        flash(_("That link no longer works. Sign in here instead."), "error")
        return redirect(url_for("auth.login"))
    login_user(user)
    return redirect(url_for(f"admin_pages.{claim.get('p', 'overview')}"))
