"""This server as a home for its own accounts (docs/IDENTITY.md): the domain
in their handles, the passports it signs for them to join other servers
with, and the sealed list of the servers each one is on, which only their
password opens."""

from urllib.parse import urlsplit

from flask import Blueprint, current_app, jsonify
from flask_login import current_user, login_required

from . import connect, passports, serverkey
from .i18n import _
from .models import User, db, get_setting
from .validation import json_body, refuse

bp = Blueprint("home", __name__, url_prefix="/api/v1/me")

MAX_LIST = 65536


def home_domain() -> str | None:
    """The host of PUBLIC_URL; for a server with no domain, its name on its
    first Connect as a subdomain of it; otherwise none yet."""
    public = current_app.config["PUBLIC_URL"]
    if public:
        return urlsplit(public).netloc.lower()
    if connect.listed() and connect.name() and connect.hosts():
        return f"{connect.name()}.{connect.hosts()[0]}"
    return None


def may_leave() -> bool:
    """Whether this server's accounts may join other servers: yes, unless
    its admin turned it off."""
    return get_setting("accounts_may_leave") != "0"


def full_handle(user) -> str | None:
    """`@name@home`, for an account from anywhere; none for this server's
    own while it has no domain."""
    if user.home:
        return f"@{user.home_name}@{user.home}"
    domain = home_domain()
    return f"@{user.handle}@{domain}" if domain else None


def home_json() -> dict | None:
    """What a server checking a passport needs: whose it is, and the key."""
    domain = home_domain()
    if domain is None:
        return None
    key = passports.b64e(serverkey.public_spki())
    return {"domain": domain, "key": key, "passports": may_leave()}


def move_in(user, moving) -> None:
    """A new account taking an identity from another home: the account id
    and identity version come with it, vouched for by the identity's own
    key, which signed the new handle (passports.move_proof). The servers the
    account is on check the same signature, against the keys they know."""
    handle = full_handle(user)
    if user.keys_version != 1 or user.home or handle is None or not isinstance(moving, dict):
        refuse(_("Only a new account here can take keys from another home."), 409)
    account, version = moving.get("account"), moving.get("keys_version")
    try:
        passports.move_check(user.signing_key, str(account), handle, str(moving.get("proof")))
    except passports.Refused:
        refuse(_("That move did not check out."), 400)
    elsewhere = User.query.filter(User.account_id == account, User.id != user.id).first()
    if not isinstance(version, int) or version < 1 or elsewhere:
        refuse(_("That account is on this server already, or its keys are not ones it had."), 409)
    user.account_id, user.keys_version = account, version


@bp.post("/passport")
@login_required
def passport():
    """A passport for this account, valid for a day, to join other servers."""
    user = current_user._get_current_object()
    if user.home:
        refuse(_("Your passports come from your home, %(home)s.") % {"home": user.home}, 403)
    if not may_leave():
        refuse(_("This server's accounts cannot join other servers."), 403)
    handle = full_handle(user)
    if handle is None:
        refuse(_("This server has no address for handles yet. Its admin sets one up first."), 409)
    if not (user.public_key and user.account_id):
        refuse(_("Set up your keys first, by signing in to the app."), 409)
    keys = {"ecdh": user.public_key, "sign": user.signing_key}
    issued = passports.issue(serverkey.private_key(), handle, user.account_id, keys, user.keys_version)
    return jsonify(passport=issued, handle=handle)


@bp.get("/servers")
@login_required
def servers():
    return jsonify(servers=current_user.server_list)


@bp.put("/servers")
@login_required
def keep_servers():
    """The sealed list, replaced whole: the server can't read it."""
    sealed = json_body().get("servers")
    if not isinstance(sealed, str) or not sealed or len(sealed) > MAX_LIST:
        refuse(_("That list of servers could not be read."))
    current_user.server_list = sealed
    db.session.commit()
    return jsonify(ok=True)
