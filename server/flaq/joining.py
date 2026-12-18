"""Accounts from other homes joining this server (docs/IDENTITY.md): which
homes it takes accounts from, each home's key, pinned the first time, and
signing in with a passport and a proof that the account holds its key."""

import json
import secrets
from datetime import UTC, datetime

import requests
from flask import Blueprint, current_app, jsonify, request
from flask_login import current_user, login_required
from itsdangerous import BadSignature, URLSafeTimedSerializer

from . import epochs, home, invites, moderation, outbound, passports, people_status, serverkey
from .auth import DEACTIVATED, THROTTLED, bearer_token
from .channels import join_default_channels
from .i18n import _
from .models import ApiToken, KnownHome, Membership, User, UserKey, db, get_setting
from .tokens import issue
from .validation import json_body, refuse

bp = Blueprint("joining", __name__, url_prefix="/api/v1/auth")

POLICIES = ("local", "list", "any")
CHALLENGE_SECONDS = 300


def policy() -> str:
    """local: this server's own accounts only (the default); list: and the
    homes the admin named; any: any Flaq home."""
    chosen = get_setting("accept_homes")
    return chosen if chosen in POLICIES else "local"


def accepted() -> list[str]:
    return (get_setting("accept_list") or "").split()


def accepts(domain: str) -> bool:
    return policy() == "any" or (policy() == "list" and domain in accepted())


def accepts_json() -> dict:
    return {"policy": policy(), "homes": accepted() if policy() == "list" else []}


def fetch_key(domain: str) -> str:
    """The key a home publishes at its /.well-known/flaq. Anyone can name a
    home, so only a public address is asked, unless the admin named it."""
    try:
        resp = outbound.get(f"https://{domain}/.well-known/flaq", timeout=5, private_ok=domain in accepted())
        said = (resp.json().get("home") if resp.status_code == 200 else None) or {}
    except (outbound.PrivateAddress, requests.RequestException, ValueError, AttributeError):
        said = {}
    if said.get("domain") != domain or not isinstance(said.get("key"), str):
        refuse(_("%(home)s could not be reached, or is not a Flaq home.") % {"home": domain}, 502)
    return said["key"]


def home_key(domain: str) -> str:
    """The home's key: as pinned, or fetched and pinned now."""
    known = db.session.get(KnownHome, domain)
    if known is None:
        known = KnownHome(domain=domain, key=fetch_key(domain))
        db.session.add(known)
        db.session.commit()
    return known.key


def _tickets() -> URLSafeTimedSerializer:
    return URLSafeTimedSerializer(current_app.config["SECRET_KEY"], salt="flaq/join")


@bp.get("/passport")
def challenge():
    """A nonce for the account's key to sign, and a ticket that vouches for it."""
    nonce = passports.b64e(secrets.token_bytes(16))
    return jsonify(nonce=nonce, ticket=_tickets().dumps(nonce), server_id=serverkey.server_id())


def _opened(passport) -> dict:
    """The passport's body, checked against its home's key and this
    server's rules about homes."""
    try:
        name, domain = passports.parse_handle(json.loads(passports.b64d(passport["body"]))["handle"])
    except (passports.Refused, ValueError, KeyError, TypeError):
        refuse(_("That passport could not be read."))
    if domain == home.home_domain():
        refuse(_("This is your home. Sign in here with your password."))
    if not accepts(domain):
        refuse(_("This server does not take accounts from %(home)s.") % {"home": domain}, 403)
    try:
        return passports.open_passport(passport, home_key(domain))
    except passports.Refused:
        refuse(_("Your passport did not check out. Sign in at your home again."), 401)


def _keys(user: User, body: dict) -> None:
    """Takes the passport's keys: the same as known, or a later identity."""
    version, keys = body["keys_version"], body["keys"]
    known = UserKey.query.filter_by(user_id=user.id, version=version).first()
    if known is not None:
        if (known.public_key, known.signing_key) != (keys["ecdh"], keys["sign"]):
            refuse(_("These keys are not the ones this server knows for this account."), 409)
        return
    if version < user.keys_version:
        refuse(_("That passport is older than one this server has seen."), 409)
    user.public_key, user.signing_key, user.keys_version = keys["ecdh"], keys["sign"], version
    db.session.add(
        UserKey(user_id=user.id, version=version, public_key=keys["ecdh"], signing_key=keys["sign"])
    )
    db.session.commit()
    convs = [cid for (cid,) in db.session.query(Membership.conversation_id).filter_by(user_id=user.id)]
    epochs.needed(convs)


def _moved(user: User, body: dict, proof) -> None:
    """The account moved to another home: its own key signed the new handle,
    and the passport carries the keys this server knows for it."""
    keys = body["keys"]
    same = (keys["ecdh"], keys["sign"], body["keys_version"]) == (
        user.public_key,
        user.signing_key,
        user.keys_version,
    )
    try:
        passports.move_check(user.signing_key or "", user.account_id, body["handle"], str(proof))
    except passports.Refused:
        same = False
    if not same:
        refuse(_("This account is already here under another handle."), 409)
    user.home, user.home_name = passports.parse_handle(body["handle"])[::-1]


def _member(body: dict, move=None, invite=None) -> User:
    """The account here: as it joined before, perhaps from a home it has
    moved from, as an admin added it, or new, which takes sign-up being
    open or an invite (invites.py)."""
    name, domain = passports.parse_handle(body["handle"])
    user = User.query.filter_by(account_id=body["account"]).first()
    if user is not None and (user.home, user.home_name) != (domain, name):
        _moved(user, body, move)
    if user is None:
        user = User.query.filter_by(home=domain, home_name=name, account_id=None).first()
    if user is None:
        invites.count(invites.door(invite))
        user = User(username=f"{body['account']}@passport", handle=User.free_handle(name), home=domain)
        user.home_name, user.password_hash, user.kdf_salt = name, "!", ""
        db.session.add(user)
    user.account_id = body["account"]
    db.session.commit()
    _keys(user, body)
    join_default_channels(user)
    return user


def _expiry(body: dict) -> datetime:
    return (
        datetime.fromisoformat(body["expires_at"].replace("Z", "+00:00")).astimezone(UTC).replace(tzinfo=None)
    )


@bp.post("/passport")
def join():
    """{passport, nonce, ticket, proof, device, invite}: signs in an
    account from another home, joining this server the first time."""
    data = json_body()
    throttle = current_app.extensions["sign_in_throttle"]
    key = (request.remote_addr or "?", "passport")
    if throttle.too_many(key):
        refuse(_(THROTTLED), 429)
    throttle.record(key)
    body = _opened(data.get("passport"))
    try:
        if _tickets().loads(str(data.get("ticket")), max_age=CHALLENGE_SECONDS) != data.get("nonce"):
            raise BadSignature("another nonce")
        passports.join_check(
            body["keys"]["sign"], serverkey.server_id(), data["nonce"], str(data.get("proof"))
        )
    except (BadSignature, passports.Refused, KeyError):
        refuse(_("That sign-in did not check out, or took too long. Try again."), 401)
    user = _member(body, data.get("move"), data.get("invite"))
    if not user.is_active and not moderation.readmit(user, data.get("invite")):
        refuse(_(DEACTIVATED), 403)
    throttle.clear(key)
    people_status.publish_user(user)
    return issue(user, data, expires_at=_expiry(body))


@bp.post("/renew")
@login_required
def renew():
    """{passport}: a fresh passport keeps this app's token for another day."""
    user = current_user._get_current_object()
    body = _opened(json_body().get("passport"))
    if user.home is None or body["account"] != user.account_id:
        refuse(_("That passport is for another account."), 403)
    _keys(user, body)
    row = ApiToken.query.filter_by(token_hash=ApiToken.digest(bearer_token() or "")).first()
    row.expires_at = _expiry(body)
    db.session.commit()
    return jsonify(expires_at=body["expires_at"])
