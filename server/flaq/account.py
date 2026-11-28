"""The signed-in person's own profile, preferences and password.

``apply_settings`` is what PATCH /api/v1/me (people.py) and the older POST
/settings both call: whichever fields are present change, the rest stay.
"""

from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from flask import Blueprint, jsonify, request, session
from flask_login import current_user, login_required, login_user

from . import people_status
from .models import HANDLE_RE, User, db
from .passwords import clean_auth
from .validation import clean_name, json_body, refuse

bp = Blueprint("account", __name__)

THEMES = ("system", "light", "dark")
NOTIFY = ("all", "mentions", "none")
FLAGS = ("notify_sound", "enter_sends", "compact")
# What a mention can't be, because it already means a group of people.
RESERVED_HANDLES = ("channel", "here", "everyone")


def _handle(raw) -> str:
    handle = (raw or "").strip().lstrip("@").lower() if isinstance(raw, str) else ""
    if not HANDLE_RE.match(handle):
        refuse("Usernames use lower-case letters, numbers, dots, dashes and underscores, up to 40.")
    clash = User.query.filter(User.handle == handle, User.id != current_user.id).first()
    if clash is not None or handle in RESERVED_HANDLES:
        refuse(f"@{handle} is taken.", 409)
    return handle


def _timezone(raw) -> str:
    """An IANA zone name such as Europe/Paris, or empty for "not set"."""
    zone = (raw or "").strip() if isinstance(raw, str) else ""
    if not zone:
        return ""
    try:
        ZoneInfo(zone)
    except (ZoneInfoNotFoundError, ValueError):
        refuse("Choose a time zone from the list.")
    return zone[:64]


def _profile(user: User, data: dict) -> None:
    if "name" in data:
        name = clean_name(data.get("name") if isinstance(data.get("name"), str) else "")
        if name is None:
            refuse("Enter your full name.")
        user.name = name
    if "title" in data:
        user.title = str(data.get("title") or "").strip()[:120]
    if "handle" in data:
        user.handle = _handle(data["handle"])
    if "timezone" in data:
        user.timezone = _timezone(data["timezone"])


def apply_settings(data: dict) -> User:
    """Profile and preferences, whichever are present; the rest unchanged.
    Every check runs before anything is saved."""
    user = current_user._get_current_object()
    _profile(user, data)
    if data.get("theme") in THEMES:
        user.theme = data["theme"]
    if data.get("notify") in NOTIFY:
        user.notify = data["notify"]
    for flag in FLAGS:
        if flag in data:
            setattr(user, flag, bool(data[flag]))
    db.session.commit()
    people_status.publish_user(user)
    return user


@bp.post("/settings")
@login_required
def settings():
    apply_settings(json_body())
    return jsonify(ok=True)


@bp.post("/account/password")
@login_required
def change_password():
    """{current, new, key_backup}: both secrets derived by the page, and the
    key backup sealed again under the new password, all or nothing."""
    data = json_body()
    if not current_user.check_password(clean_auth(data.get("current"))):
        refuse("Your current password isn't right.", 403)
    new = clean_auth(data.get("new"))
    user = current_user._get_current_object()
    if user.public_key is not None:
        from .keys import clean_backup

        user.key_backup = clean_backup(data.get("key_backup"))
    user.set_password(new)
    db.session.commit()
    # Every other session of this account ends with the old password; this
    # one carries on under the new one.
    csrf = session.get("_csrf")
    login_user(user, remember=bool(request.cookies.get("remember_token")))
    if csrf:
        session["_csrf"] = csrf
    return jsonify(ok=True)
