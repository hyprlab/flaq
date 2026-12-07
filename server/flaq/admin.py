"""Instance settings, registration and the people on the server, for admins
only. Every route is behind ``admin_required``, which checks before the view
looks anything up."""

import secrets

from flask import Blueprint, current_app, jsonify
from flask_login import current_user
from sqlalchemy import func

from . import connect, epochs, events, forgot, home, joining, passports, people_status
from .formats import file_size
from .i18n import N_, _
from .models import ApiToken, Conversation, File, Membership, Message, User, db, set_setting
from .models.base import iso
from .owner import OWNER_STAYS, spare_owner
from .passwords import clean_auth
from .security import admin_required
from .serialize import user_json
from .validation import (
    EMAIL_TAKEN,
    bounded_int,
    check,
    clean_email,
    clean_name,
    email_problem,
    json_body,
    refuse,
)

bp = Blueprint("admin", __name__, url_prefix="/admin")

INSTANCE_SETTINGS = {
    # key: (lowest, highest, how the error names it; bounded_int translates it)
    "worker_minutes": (0, 1440, N_("The background interval")),
    "max_upload_mb": (1, 4096, N_("The largest upload")),
    "max_voice_kbps": (8, 384, N_("The highest voice bitrate")),
    "max_stream_height": (720, 2160, N_("The highest stream resolution")),
    "max_stream_fps": (15, 60, N_("The highest stream frame rate")),
}


def stats() -> dict:
    """The numbers on the console's overview. Keys are named so none
    clashes with a dict method, which Jinja would render instead."""
    return {
        "people": User.query.filter_by(is_active=True).count(),
        "channels": Conversation.query.filter(Conversation.kind.in_(("channel", "private"))).count(),
        "messages": Message.query.filter(Message.deleted_at.is_(None)).count(),
        "storage": file_size(db.session.query(func.sum(File.size)).scalar() or 0),
        "sockets": current_app.extensions["hub"].count(),
    }


def person_json(user: User, messages: int = 0) -> dict:
    """A row of the people list: the public profile, the email, and more."""
    data = user_json(user)
    email = f"@{user.home_name}@{user.home}" if user.home else user.username
    data.update(email=email, created_at=iso(user.created_at), messages=messages)
    return data


@bp.get("/users")
@admin_required
def people():
    counts = dict(
        db.session.query(Message.user_id, func.count(Message.id))
        .filter(Message.deleted_at.is_(None))
        .group_by(Message.user_id)
        .all()
    )
    users = User.query.order_by(User.created_at, User.id).all()
    return jsonify(users=[person_json(u, counts.get(u.id, 0)) for u in users], stats=stats())


@bp.post("/instance")
@admin_required
def instance():
    data = json_body()
    for key, (low, high, label) in INSTANCE_SETTINGS.items():
        if key in data:
            # Saved as each passes: a later bad value leaves earlier ones saved.
            set_setting(key, str(bounded_int(data[key], low, high, label)))
    return jsonify(ok=True)


@bp.post("/registration")
@admin_required
def registration():
    open_ = bool(json_body().get("open"))
    set_setting("registration_open", "1" if open_ else "0")
    return jsonify(ok=True, open=open_)


@bp.post("/users")
@admin_required
def create_user():
    data = json_body()
    if data.get("handle"):
        return _add_from_elsewhere(data)
    username = clean_email(data.get("username"))
    check(email_problem(username))
    auth = clean_auth(data.get("auth"))  # the admin's page derived it from the password they chose
    if User.find(username):
        refuse(_(EMAIL_TAKEN), 409)
    user = User.create(username, auth, name=clean_name(data.get("name")), is_admin=bool(data.get("is_admin")))
    people_status.publish_user(user)
    return jsonify(ok=True, id=user.id, user=person_json(user))


def _add_from_elsewhere(data: dict):
    """Someone from another home, by handle, so a server not taking new
    accounts lets them join: their first passport fills in the rest."""
    try:
        name, domain = passports.parse_handle(data["handle"])
    except passports.Refused:
        refuse(_("Give a handle such as @ana@chat.example.org."))
    if User.query.filter_by(home=domain, home_name=name).first():
        refuse(_("@%(name)s@%(home)s is already here.") % {"name": name, "home": domain}, 409)
    user = User(username=f"{secrets.token_hex(8)}@passport", handle=User.free_handle(name), home=domain)
    user.home_name, user.name, user.password_hash, user.kdf_salt = name, clean_name(data.get("name")), "!", ""
    db.session.add(user)
    db.session.commit()
    return jsonify(ok=True, id=user.id, user=person_json(user))


def _someone_else(user_id: int, refusal: str) -> User:
    """The user, unless it is the admin asking; `refusal` is marked with N_."""
    user = db.get_or_404(User, user_id)
    if user.id == current_user.id:
        refuse(_(refusal))
    return user


@bp.post("/users/<int:user_id>/password")
@admin_required
def reset_password(user_id):
    """A new password ends the account's sessions and signs out its apps,
    so a reset also locks out whoever had the old one. Nobody can open the
    old key backup without the old password, so the identity goes too: the
    next sign-in makes a new one, and other members' apps share keys with it."""
    user = db.get_or_404(User, user_id)
    spare_owner(user, N_("The server's owner changes their password in their own account settings."))
    if user.home:
        refuse(_("Only their home, %(home)s, can reset their password.") % {"home": user.home})
    forgot.start_over(user, clean_auth(json_body().get("auth")))
    return jsonify(ok=True)


@bp.post("/homes")
@admin_required
def homes():
    """{policy, homes, may_leave}: which homes this server takes accounts
    from, and whether its own may join other servers (docs/IDENTITY.md)."""
    data = json_body()
    if "policy" in data:
        if data["policy"] not in joining.POLICIES:
            refuse(_("Choose which homes to take accounts from."))
        set_setting("accept_homes", data["policy"])
    if "homes" in data:
        found = [h.lower().removeprefix("https://").rstrip("/") for h in str(data["homes"] or "").split()]
        bad = next((h for h in found if not passports.home_ok(h)), None)
        if bad:
            refuse(_("%(home)s is not a host name, such as chat.example.org.") % {"home": bad})
        set_setting("accept_list", " ".join(dict.fromkeys(found)))
    if "may_leave" in data:
        set_setting("accounts_may_leave", "1" if data["may_leave"] else "0")
    return jsonify(homes=homes_json())


def homes_json() -> dict:
    return joining.accepts_json() | {"may_leave": home.may_leave()}


@bp.post("/users/<int:user_id>/toggle-admin")
@admin_required
def toggle_admin(user_id):
    user = _someone_else(user_id, N_("You cannot change your own admin status."))
    spare_owner(user, OWNER_STAYS)
    user.is_admin = not user.is_admin
    db.session.commit()
    people_status.publish_user(user)
    return jsonify(ok=True, is_admin=user.is_admin)


@bp.post("/users/<int:user_id>/active")
@admin_required
def set_active(user_id):
    """Deactivate or reactivate. A deactivated account can't sign in, its
    apps are signed out, and its messages stay, as in Slack."""
    user = _someone_else(user_id, N_("You cannot deactivate your own account."))
    spare_owner(user, N_("The server's owner can't be deactivated."))
    user.is_active = bool(json_body().get("active"))
    if not user.is_active:
        ApiToken.query.filter_by(user_id=user.id).delete()
    db.session.commit()
    people_status.publish_user(user)
    if not user.is_active:
        # Its open windows, on every worker, sign out now rather than at their next request.
        events.to_user(user.id, {"type": "session.ended"})
        # And what is said after this is sealed under keys its devices don't hold.
        epochs.needs_rotation(
            cid for (cid,) in db.session.query(Membership.conversation_id).filter_by(user_id=user.id)
        )
        # Invite links they may have kept stop leading to this server.
        connect.reset_invite()
    return jsonify(ok=True, active=user.is_active)
