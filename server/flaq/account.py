"""The signed-in person's own profile, preferences and password.

``apply_settings`` is what PATCH /api/v1/me (people.py) calls: whichever
fields are present change, the rest stay.
"""

from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import people_status
from .auth import bearer_token
from .i18n import _
from .models import HANDLE_RE, ApiToken, User, db
from .passwords import clean_auth
from .validation import clean_name, json_body, refuse

bp = Blueprint("account", __name__)

THEMES = ("system", "light", "dark")
NOTIFY = ("all", "mentions", "none")
FLAGS = (
    "notify_sound",
    "enter_sends",
    "compact",
    "suppress_everyone",
    "suppress_roles",
    "allow_dms",
    "allow_friend_requests",
)
MAX_BIO = 190  # as Discord's About Me
# What a mention can't be, because it already means a group of people.
RESERVED_HANDLES = ("channel", "here", "everyone")


def checked_handle(raw, user_id: int | None = None) -> str:
    """A username someone chose, refused unless it fits the rules and no
    one but `user_id` has it."""
    handle = (raw or "").strip().lstrip("@").lower() if isinstance(raw, str) else ""
    if not HANDLE_RE.match(handle):
        refuse(
            _("Usernames use lower-case letters, numbers, dots, dashes and underscores, up to 40 characters.")
        )
    clash = User.query.filter(User.handle == handle)
    if user_id is not None:
        clash = clash.filter(User.id != user_id)
    if clash.first() is not None or handle in RESERVED_HANDLES:
        refuse(_("@%(handle)s is taken.") % {"handle": handle}, 409)
    return handle


def _timezone(raw) -> str:
    """An IANA zone name such as Europe/Paris, or empty for "not set"."""
    zone = (raw or "").strip() if isinstance(raw, str) else ""
    if not zone:
        return ""
    try:
        ZoneInfo(zone)
    except (ZoneInfoNotFoundError, ValueError):
        refuse(_("Choose a time zone from the list."))
    return zone[:64]


def _profile(user: User, data: dict) -> None:
    if "name" in data:
        name = clean_name(data.get("name") if isinstance(data.get("name"), str) else "")
        if name is None:
            refuse(_("Enter your full name."))
        user.name = name
    if "title" in data:
        user.title = str(data.get("title") or "").strip()[:120]
    if "handle" in data:
        user.handle = checked_handle(data["handle"], current_user.id)
    if "timezone" in data:
        user.timezone = _timezone(data["timezone"])
    if "pronouns" in data:
        user.pronouns = str(data.get("pronouns") or "").strip()[:40]
    if "bio" in data:
        user.bio = str(data.get("bio") or "").strip()[:MAX_BIO]
    if "accent_color" in data:
        user.accent_color = _color(data["accent_color"])


def _color(raw) -> int | None:
    """0xRRGGBB, or None for none."""
    if raw is None:
        return None
    if not isinstance(raw, int) or isinstance(raw, bool) or not 0 <= raw <= 0xFFFFFF:
        refuse(_("Choose a color."))
    return raw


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


@bp.post("/api/v1/me/password")
@login_required
def change_password():
    """{current, new, key_backup}: both secrets derived by the app, and the key
    backup sealed again under the new password, all or nothing. The account's
    other apps are signed out; the one asking carries on."""
    data = json_body()
    if not current_user.check_password(clean_auth(data.get("current"))):
        refuse(_("Your current password is not right."), 403)
    new = clean_auth(data.get("new"))
    user = current_user._get_current_object()
    if user.public_key is not None:
        from .keys import clean_backup

        user.key_backup = clean_backup(data.get("key_backup"))
    user.set_password(new)
    token = bearer_token()
    others = ApiToken.query.filter(ApiToken.user_id == user.id)
    if token:
        others = others.filter(ApiToken.token_hash != ApiToken.digest(token))
    others.delete(synchronize_session=False)
    db.session.commit()
    return jsonify(ok=True)
