"""/api/v1 routes for end-to-end keys: a person's identity and its backup,
their envelopes, new epochs, and sharing keys with members who lack them
(docs/ENCRYPTION.md, docs/API.md)."""

import json

from flask import Blueprint, jsonify, request
from flask_login import current_user, login_required

from . import access, epochs, home, passports, people_status
from .i18n import _
from .models import ConversationKey, Membership, UserKey, db
from .validation import json_body, refuse

bp = Blueprint("keys", __name__, url_prefix="/api/v1")

MAX_BACKUP = 4000
PAGE = 1000


def identity_json(user) -> dict:
    return {
        "public_key": user.public_key,
        "signing_key": user.signing_key,
        "kem_key": user.kem_key,
        "kem_sig": user.kem_sig,
        "key_backup": user.key_backup,
        "keys_version": user.keys_version,
    }


def clean_backup(raw) -> str:
    if not isinstance(raw, str) or not 40 < len(raw) <= MAX_BACKUP:
        refuse(_("That key backup could not be read."))
    return raw


@bp.get("/keys/identity")
@login_required
def identity():
    return jsonify(identity_json(current_user))


@bp.post("/keys/unlock")
@login_required
def unlock():
    """For a browser signed in without its keys: the password's sign-in
    secret proves it is the person, and the answer is the backup to open
    (or nothing, and the page makes a first identity)."""
    from flask import current_app

    from .auth import THROTTLED
    from .passwords import clean_auth

    throttle = current_app.extensions["sign_in_throttle"]
    key = (request.remote_addr or "?", current_user.username.lower())
    if throttle.too_many(key):
        refuse(_(THROTTLED), 429)
    if not current_user.check_password(clean_auth(json_body().get("auth"))):
        throttle.record(key)
        refuse(_("That password is not right."), 401)
    throttle.clear(key)
    return jsonify(identity_json(current_user))


@bp.put("/keys/identity")
@login_required
def make_identity():
    """The first identity, or the next after a reset. An identity already in
    place is never replaced from here: that would strand its keys."""
    user = current_user._get_current_object()
    if user.public_key is not None:
        refuse(_("This account already has its keys."), 409)
    data = json_body()
    user.public_key = epochs.clean_public_key(data.get("public_key"))
    user.signing_key = epochs.clean_public_key(data.get("signing_key"))
    user.key_backup = clean_backup(data.get("key_backup"))
    if data.get("kem_key") is not None:
        user.kem_key, user.kem_sig = epochs.clean_kem(data["kem_key"], data.get("kem_sig"), user.signing_key)
    user.keys_version += 1
    # The account's permanent id comes from its first signing key, or moves
    # in with it from another home (docs/IDENTITY.md).
    user.account_id = user.account_id or passports.account_id(user.signing_key)
    if data.get("moving"):
        home.move_in(user, data["moving"])
    db.session.add(
        UserKey(
            user_id=user.id,
            version=user.keys_version,
            public_key=user.public_key,
            signing_key=user.signing_key,
            kem_key=user.kem_key,
            kem_sig=user.kem_sig,
        )
    )
    db.session.commit()
    people_status.publish_user(user)
    convs = [cid for (cid,) in db.session.query(Membership.conversation_id).filter_by(user_id=user.id)]
    epochs.needed(convs)
    return jsonify(identity_json(user))


@bp.put("/keys/kem")
@login_required
def add_kem():
    """The ML-KEM key of an identity made without one, added once, signed by
    the identity. Where this server keeps the backup, it comes too, sealed
    again to hold the key, so the account's other apps find it there."""
    user = current_user._get_current_object()
    if user.public_key is None:
        refuse(_("Your keys are not set up yet. Sign in again."), 409)
    data = json_body()
    kem_key, kem_sig = epochs.clean_kem(data.get("kem_key"), data.get("kem_sig"), user.signing_key)
    if user.kem_key is not None:
        if user.kem_key != kem_key:
            refuse(_("This account already has its keys."), 409)
        return jsonify(identity_json(user))
    if user.key_backup is not None:
        user.key_backup = clean_backup(data.get("key_backup"))
    user.kem_key, user.kem_sig = kem_key, kem_sig
    UserKey.query.filter_by(user_id=user.id, version=user.keys_version).update(
        {"kem_key": kem_key, "kem_sig": kem_sig}
    )
    db.session.commit()
    people_status.publish_user(user)
    return jsonify(identity_json(user))


@bp.get("/users/<int:user_id>/keys")
@login_required
def history(user_id):
    """Every identity a person has had, oldest first, to check old signatures."""
    rows = UserKey.query.filter_by(user_id=user_id).order_by(UserKey.version)
    return jsonify(
        keys=[
            {
                "version": k.version,
                "public_key": k.public_key,
                "signing_key": k.signing_key,
                "kem_key": k.kem_key,
                "kem_sig": k.kem_sig,
            }
            for k in rows
        ]
    )


@bp.get("/keys")
@login_required
def mine():
    """The person's envelopes for their current identity, by id; ?after= pages."""
    after = request.args.get("after", 0, type=int)
    rows = (
        ConversationKey.query.filter(
            ConversationKey.user_id == current_user.id,
            ConversationKey.keys_version == current_user.keys_version,
            ConversationKey.id > after,
        )
        .order_by(ConversationKey.id)
        .limit(PAGE + 1)
        .all()
    )
    return jsonify(
        keys=[
            {
                "id": k.id,
                "conversation_id": k.conversation_id,
                "epoch": k.epoch,
                "envelope": json.loads(k.envelope),
            }
            for k in rows[:PAGE]
        ],
        more=len(rows) > PAGE,
    )


@bp.get("/conversations/<int:conv_id>/keys")
@login_required
def conversation_keys(conv_id):
    """What an app needs to send in a conversation: the current epoch, whether
    it must make a new one (or should, to make it hybrid all through), who a
    new one must reach, and its own envelopes."""
    conv, _mine = access.member_conversation(conv_id)
    rows = ConversationKey.query.filter_by(
        conversation_id=conv.id, user_id=current_user.id, keys_version=current_user.keys_version
    )
    return jsonify(
        current_epoch=conv.current_epoch,
        needs_rotation=conv.needs_rotation,
        classic=epochs.classic(conv),
        recipients=[{"user_id": u, "keys_version": v} for u, v in epochs.recipients(conv.id).items()],
        keys=[{"epoch": k.epoch, "envelope": json.loads(k.envelope)} for k in rows],
    )


@bp.post("/conversations/<int:conv_id>/epochs")
@login_required
def new_epoch(conv_id):
    conv, _mine = access.member_conversation(conv_id)
    if current_user.public_key is None:
        refuse(_("Your keys are not set up yet. Sign in again."), 409)
    data = json_body()
    if not isinstance(data.get("epoch"), int):
        refuse(_("Say which epoch this is."))
    epochs.rotate(conv, data["epoch"], data.get("envelopes"))
    return jsonify(epoch=conv.current_epoch), 201


@bp.get("/keys/requests")
@login_required
def requests_():
    return jsonify(requests=epochs.requests(current_user))


@bp.post("/keys/share")
@login_required
def share():
    return jsonify(shared=epochs.share(json_body().get("envelopes")))
