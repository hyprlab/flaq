"""Conversation keys, as far as the server takes part: it stores envelopes it
can't open and checks that they go where they should (docs/ENCRYPTION.md).

An epoch is made by an app, with an envelope for every member who has an
identity. Members' apps then share epochs with whoever lacks them (a
newcomer, someone whose identity was reset), so the whole history stays
readable. The server only decides who may receive what, and tells apps when
there is something to share, or when an epoch should give way to one that
only hybrid envelopes carry.
"""

import base64
import json

from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.serialization import load_der_public_key
from flask_login import current_user
from sqlalchemy.orm import aliased

from . import events, kem, passports
from .i18n import _
from .models import Conversation, ConversationKey, Membership, User, db
from .validation import refuse

ENVELOPE_FIELDS = {"eph": 200, "iv": 24, "ct": 80, "sig": 100}
KEM_FIELD = 1460  # 1088 bytes of ML-KEM-768 ciphertext, in base64url
MAX_SHARE = 500


def _b64(text) -> bytes:
    if not isinstance(text, str):
        raise ValueError
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def clean_public_key(raw) -> str:
    """A P-256 public key in SPKI, base64url, or a refusal."""
    try:
        key = load_der_public_key(_b64(raw))
    except (ValueError, TypeError):
        refuse(_("That key is not a public key."))
    if not isinstance(key, ec.EllipticCurvePublicKey) or key.curve.name != "secp256r1":
        refuse(_("Keys must be P-256."))
    return raw


def clean_kem(raw_key, raw_sig, signing_key: str) -> tuple[str, str]:
    """An ML-KEM-768 public key and the identity's signature over it, or a
    refusal: what the server hands out as someone's key must be theirs."""
    try:
        kem.load_public(raw_key)
        passports.verify(signing_key, kem.signed(raw_key), raw_sig)
    except (ValueError, TypeError, passports.Refused):
        refuse(_("That key is not a public key."))
    return raw_key, raw_sig


def clean_envelope(raw, recipient_version: int) -> str:
    """An envelope's fields, checked for shape (the server can't check more),
    signed by the person sending it, and wrapped for the recipient's identity
    as it is now: one made for an identity a reset just replaced would never
    open, and never be asked for again."""
    if (
        not isinstance(raw, dict)
        or raw.get("by") != current_user.id
        or raw.get("kv") != current_user.keys_version
    ):
        refuse(_("That key envelope could not be read."))
    if raw.get("rv") != recipient_version or isinstance(raw.get("rv"), bool):
        refuse(_("Someone's keys changed while this was being made. Try again."), 409)
    fields = {**ENVELOPE_FIELDS, **({"kem": KEM_FIELD} if "kem" in raw else {})}
    try:
        for field, longest in fields.items():
            if len(raw[field]) > longest:
                raise ValueError
            _b64(raw[field])
    except (KeyError, ValueError, TypeError):
        refuse(_("That key envelope could not be read."))
    return json.dumps({k: raw[k] for k in (*fields, "by", "kv", "rv")}, separators=(",", ":"))


def recipients(conv_id: int) -> dict[int, int]:
    """{user id: keys_version} of the members an epoch must reach: the active
    ones with an identity."""
    rows = (
        db.session.query(User.id, User.keys_version)
        .join(Membership, Membership.user_id == User.id)
        .filter(Membership.conversation_id == conv_id, User.is_active.is_(True), User.public_key.isnot(None))
    )
    return dict(rows.all())


def holds(user: User, conv_id: int, epoch: int) -> bool:
    return (
        ConversationKey.query.filter_by(
            conversation_id=conv_id, epoch=epoch, user_id=user.id, keys_version=user.keys_version
        ).first()
        is not None
    )


def classic(conv: Conversation) -> bool:
    """Whether the current epoch should give way to a new one: some member
    holds it in an envelope without ML-KEM, and every member it must reach
    now has an ML-KEM key, so the next one can be hybrid all through."""
    wanted = recipients(conv.id)
    if conv.current_epoch == 0 or not wanted:
        return False
    old = ConversationKey.query.filter(
        ConversationKey.conversation_id == conv.id,
        ConversationKey.epoch == conv.current_epoch,
        ConversationKey.user_id.in_(list(wanted)),
        ConversationKey.hybrid.is_(False),
    )
    lacking = User.query.filter(User.id.in_(list(wanted)), User.kem_key.is_(None))
    return old.first() is not None and lacking.first() is None


def _store(conv_id: int, epoch: int, user_id: int, version: int, envelope: str) -> None:
    hybrid = "kem" in json.loads(envelope)
    row = ConversationKey.query.filter_by(conversation_id=conv_id, epoch=epoch, user_id=user_id).first()
    if row is None:
        db.session.add(
            ConversationKey(
                conversation_id=conv_id,
                epoch=epoch,
                user_id=user_id,
                keys_version=version,
                envelope=envelope,
                hybrid=hybrid,
            )
        )
    else:  # an envelope for an identity since replaced
        row.keys_version, row.envelope, row.hybrid = version, envelope, hybrid


def _announce(conv_id: int, epoch: int, envelopes: dict[int, str]) -> None:
    for uid, envelope in envelopes.items():
        events.to_user(
            uid,
            {
                "type": "keys.added",
                "conversation_id": conv_id,
                "epoch": epoch,
                "envelope": json.loads(envelope),
            },
        )


def rotate(conv: Conversation, epoch, raw: dict) -> None:
    """Start epoch, which must be the next one, with an envelope for exactly
    the members it must reach."""
    if epoch != conv.current_epoch + 1:
        refuse(_("Someone else just changed this conversation's key. Try again."), 409)
    wanted = recipients(conv.id)
    if not isinstance(raw, dict) or {str(uid) for uid in wanted} != set(raw):
        refuse(_("The members changed while the key was being made. Try again."), 409)
    envelopes = {uid: clean_envelope(raw[str(uid)], wanted[uid]) for uid in wanted}
    for uid, envelope in envelopes.items():
        _store(conv.id, epoch, uid, wanted[uid], envelope)
    conv.current_epoch, conv.needs_rotation = epoch, False
    db.session.commit()
    _announce(conv.id, epoch, envelopes)
    events.to_conversation(
        conv.id, {"type": "conversation.epoch", "conversation_id": conv.id, "epoch": epoch}
    )


def requests(user: User) -> list[dict]:
    """What this person's app can share: every (conversation, epoch) it holds
    in a conversation it is still in, for every member who should and doesn't."""
    mine, theirs, member = aliased(ConversationKey), aliased(ConversationKey), aliased(User)
    still_in = db.session.query(Membership.conversation_id).filter(Membership.user_id == user.id)
    rows = (
        db.session.query(mine.conversation_id, mine.epoch, member.id, member.keys_version)
        .join(Membership, Membership.conversation_id == mine.conversation_id)
        .join(member, member.id == Membership.user_id)
        .outerjoin(
            theirs,
            (theirs.conversation_id == mine.conversation_id)
            & (theirs.epoch == mine.epoch)
            & (theirs.user_id == member.id)
            & (theirs.keys_version == member.keys_version),
        )
        .filter(mine.user_id == user.id, mine.keys_version == user.keys_version)
        .filter(mine.conversation_id.in_(still_in))
        .filter(member.public_key.isnot(None), member.is_active.is_(True), theirs.id.is_(None))
        .order_by(mine.conversation_id, mine.epoch)
        .limit(MAX_SHARE)
    )
    return [{"conversation_id": c, "epoch": e, "user_id": u, "keys_version": v} for c, e, u, v in rows]


def _member(user_id: int, conv_id: int) -> bool:
    return Membership.query.filter_by(conversation_id=conv_id, user_id=user_id).first() is not None


def _share_one(item) -> tuple[int, int, int, str] | None:
    """One envelope for a member who lacks it. One they already hold is left
    alone: a share never replaces a key that works."""
    try:
        conv_id, epoch, uid = int(item["conversation_id"]), int(item["epoch"]), int(item["user_id"])
    except (KeyError, TypeError, ValueError):
        refuse(_("That key share could not be read."))
    recipient = db.session.get(User, uid)
    if (
        recipient is None
        or recipient.public_key is None
        or not recipient.is_active
        or not _member(uid, conv_id)
    ):
        refuse(_("That person is not in the conversation."), 404)
    if not _member(current_user.id, conv_id) or not holds(current_user, conv_id, epoch):
        refuse(_("You can only share keys you hold."), 403)
    envelope = clean_envelope(item.get("envelope"), recipient.keys_version)
    if holds(recipient, conv_id, epoch):
        return None
    _store(conv_id, epoch, uid, recipient.keys_version, envelope)
    return conv_id, epoch, uid, envelope


def share(items) -> int:
    if not isinstance(items, list) or len(items) > MAX_SHARE:
        refuse(_("Share at most 500 keys at a time."))
    done = [shared for shared in map(_share_one, items) if shared]
    db.session.commit()
    for conv_id, epoch, uid, envelope in done:
        _announce(conv_id, epoch, {uid: envelope})
    return len(done)


def needed(conv_ids, user_ids=None) -> None:
    """Tell the members of these conversations that someone lacks keys their
    apps can share. A plain nudge: each app asks what it can do."""
    ids = set(user_ids or [])
    if not user_ids:
        rows = db.session.query(Membership.user_id).filter(Membership.conversation_id.in_(list(conv_ids)))
        ids = {uid for (uid,) in rows}
    events.publish(ids, {"type": "keys.needed"})


def needs_rotation(conv_ids) -> None:
    """Someone can no longer be trusted with what comes next (they left, or
    were deactivated): the next app to send makes a new epoch."""
    ids = list(conv_ids)
    if ids:
        Conversation.query.filter(Conversation.id.in_(ids)).update(
            {"needs_rotation": True}, synchronize_session=False
        )
        db.session.commit()
        for conv_id in ids:
            events.to_conversation(conv_id, {"type": "conversation.rotate", "conversation_id": conv_id})
