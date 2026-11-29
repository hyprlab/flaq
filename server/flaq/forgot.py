"""A forgotten password, set again by email (mail.py): the app asks for a
link, and the link opens a page here that derives the new sign-in secret in
the browser, as the apps do, so the password never reaches the server.

A link works once, within an hour: it carries a stamp of the password, so
setting one ends it. The page asks before it changes anything, so a mail
scanner that follows links can't. Only the old password opens the key
backup, so a new one starts a new identity, as an admin's reset does."""

from flask import Blueprint, current_app, jsonify, render_template, request
from itsdangerous import BadSignature, URLSafeTimedSerializer

from . import mail, people_status
from .auth import THROTTLED
from .home import full_handle
from .i18n import _
from .instance import server_name
from .models import ApiToken, User, db
from .passwords import clean_auth
from .validation import json_body, refuse

bp = Blueprint("forgot", __name__)

LINK_SECONDS = 3600


def start_over(user: User, auth: str) -> None:
    """A new password nobody had: its apps are signed out, so whoever had
    the old one is too, and the identity goes, since nobody can open its
    backup. The next sign-in makes a new one, and other members' apps share
    keys with it."""
    user.set_password(auth)
    user.forget_identity()
    ApiToken.query.filter_by(user_id=user.id).delete()
    db.session.commit()
    people_status.publish_user(user)


def _links() -> URLSafeTimedSerializer:
    return URLSafeTimedSerializer(current_app.config["SECRET_KEY"], salt="flaq/reset")


def _resettable(email: str) -> User | None:
    """This server's own active account at that address. One from another
    home sets its password there."""
    user = User.find(email)
    return user if user is not None and user.is_active and not user.home else None


def _mail(user: User, link: str) -> tuple[str, str]:
    """(subject, body), in the language of whoever asked."""
    account = full_handle(user) or user.username
    body = _(
        "Someone, probably you, asked to set a new password for %(account)s on %(server)s.\n\n"
        "Set it here: %(link)s\n\n"
        "Your old password is the only key to your keys, so a new one starts a new identity: the people "
        "you talk with share their conversations with it again, and see that your security code changed. "
        "Every device signed in to the account is signed out. The link works once, within an hour. "
        "If it was not you, ignore this message."
    ) % {"account": account, "server": server_name(), "link": link}
    return _("Set a new password for Flaq"), body


@bp.post("/api/v1/auth/forgot")
def forgot():
    """{email}: emails a link that sets a new password, if the address has
    an account here; the answer is the same either way."""
    server = mail.smtp()
    if server is None or not mail.offers_resets():
        refuse(_("This server does not send email. Ask its admin to set a new password for you."), 409)
    throttle = current_app.extensions["sign_in_throttle"]
    key = (request.remote_addr or "?", "forgot")
    if throttle.too_many(key):
        refuse(_(THROTTLED), 429)
    throttle.record(key)
    user = _resettable(str(json_body().get("email") or ""))
    if user is not None:
        token = _links().dumps({"u": user.id, "s": user.password_stamp})
        mail.later(server, user.username, *_mail(user, f"{mail.link_base()}/account/reset/{token}"))
    return jsonify(ok=True)


def _holder(token: str) -> User | None:
    """The account the link is for, while it still works."""
    try:
        claim = _links().loads(token, max_age=LINK_SECONDS)
    except BadSignature:
        return None
    user = db.session.get(User, int(claim.get("u", 0)))
    if user is None or not user.is_active or user.home or user.password_stamp != claim.get("s"):
        return None
    return user


def _gone():
    message = _("This link was used already, or is more than an hour old. Ask for a new one in the app.")
    return render_template("error.html", code=410, title=_("This link has run out"), message=message), 410


@bp.get("/account/reset/<token>")
def page(token):
    user = _holder(token)
    if user is None:
        return _gone()
    return render_template("auth/reset.html", email=user.username, account=full_handle(user) or user.username)


@bp.post("/account/reset/<token>")
def reset(token):
    """{auth}: the new password's sign-in secret, derived in the page."""
    user = _holder(token)
    if user is None:
        refuse(_("This link was used already, or is more than an hour old."), 410)
    start_over(user, clean_auth(json_body().get("auth")))
    return jsonify(ok=True)
