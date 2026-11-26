"""Instance settings, registration and the people on the server, for admins
only. Every route is behind ``admin_required``, which checks before the view
looks anything up."""

from flask import Blueprint, current_app, jsonify
from flask_login import current_user
from sqlalchemy import func

from . import epochs, events, people_status, turnstile
from .models import ApiToken, Conversation, File, Membership, Message, User, db, int_setting, set_setting
from .models.base import iso
from .passwords import clean_auth
from .security import admin_required
from .serialize import user_json
from .validation import (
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
    # key: (lowest, highest, how the error names it)
    "worker_minutes": (0, 1440, "The background interval"),
    "max_upload_mb": (1, 4096, "The largest upload"),
}


def file_size(n: int) -> str:
    """Bytes as a person reads them: 0 MB, 12.4 MB, 3.1 GB."""
    if n >= 1024**3:
        return f"{n / 1024**3:.1f} GB"
    return f"{round(n / 1024**2, 1):g} MB"


def stats() -> dict:
    """The numbers at the top of the Admin section. Keys are named so none
    clashes with a dict method, which Jinja would render instead."""
    return {
        "people": User.query.filter_by(is_active=True).count(),
        "channels": Conversation.query.filter(Conversation.kind.in_(("channel", "private"))).count(),
        "messages": Message.query.filter(Message.deleted_at.is_(None)).count(),
        "storage": file_size(db.session.query(func.sum(File.size)).scalar() or 0),
        "sockets": current_app.extensions["hub"].count(),
    }


def pane_context() -> dict:
    """What the Admin and Security sections render with. Empty for anyone
    else, so the queries never run for an ordinary account. The people list
    is fetched when the section opens (GET /admin/users), not on every page."""
    if not current_user.is_admin:
        return {}
    return {
        "admin_stats": stats(),
        "inst_worker": int_setting("worker_minutes", current_app.config["WORKER_MINUTES"]),
        "inst_upload": int_setting("max_upload_mb", current_app.config["MAX_UPLOAD_MB"]),
        "turnstile": turnstile.status(),
    }


def person_json(user: User, messages: int = 0) -> dict:
    """A row of the people list: the public profile, the email, and more."""
    data = user_json(user)
    data.update(email=user.username, created_at=iso(user.created_at), messages=messages)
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
    username = clean_email(data.get("username"))
    check(email_problem(username))
    auth = clean_auth(data.get("auth"))  # the admin's page derived it from the password they chose
    if User.find(username):
        refuse("An account with that email already exists.", 409)
    user = User.create(username, auth, name=clean_name(data.get("name")), is_admin=bool(data.get("is_admin")))
    people_status.publish_user(user)
    return jsonify(ok=True, id=user.id, user=person_json(user))


def _someone_else(user_id: int, refusal: str) -> User:
    user = db.get_or_404(User, user_id)
    if user.id == current_user.id:
        refuse(refusal)
    return user


@bp.post("/users/<int:user_id>/password")
@admin_required
def reset_password(user_id):
    """A new password ends the account's sessions and signs out its apps,
    so a reset also locks out whoever had the old one. Nobody can open the
    old key backup without the old password, so the identity goes too: the
    next sign-in makes a new one, and other members' apps share keys with it."""
    user = db.get_or_404(User, user_id)
    user.set_password(clean_auth(json_body().get("auth")))
    user.forget_identity()
    ApiToken.query.filter_by(user_id=user.id).delete()
    db.session.commit()
    people_status.publish_user(user)
    return jsonify(ok=True)


@bp.post("/users/<int:user_id>/toggle-admin")
@admin_required
def toggle_admin(user_id):
    user = _someone_else(user_id, "You can't change your own admin status.")
    user.is_admin = not user.is_admin
    db.session.commit()
    people_status.publish_user(user)
    return jsonify(ok=True, is_admin=user.is_admin)


@bp.post("/users/<int:user_id>/active")
@admin_required
def set_active(user_id):
    """Deactivate or reactivate. A deactivated account can't sign in, its
    apps are signed out, and its messages stay, as in Slack."""
    user = _someone_else(user_id, "You can't deactivate your own account.")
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
    return jsonify(ok=True, active=user.is_active)
