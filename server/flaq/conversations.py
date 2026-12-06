"""/api/v1 routes for conversations: listing, browsing, making, joining,
membership settings, and read positions."""

from datetime import timedelta

from flask import Blueprint, jsonify, request
from flask_login import current_user, login_required
from sqlalchemy import func, select

from . import access, actions, channels, events, unreads, voice_channels
from .channels import id_list
from .i18n import N_, _
from .models import Conversation, Membership, User, db, utcnow
from .serialize import conversation_json, user_json
from .validation import bounded_int, json_body, refuse

bp = Blueprint("conversations", __name__, url_prefix="/api/v1")

MAX_MUTE = 30 * 24 * 60  # a mute for a while: up to a month; longer is until unmuted


def _json(conv: Conversation, mine, counts=None) -> dict:
    ids = events.member_ids(conv.id)
    data = conversation_json(conv, mine, ids if conv.is_direct else None, counts)
    data["member_count"] = len(ids)
    return data


def _member_counts(ids) -> dict[int, int]:
    rows = (
        db.session.query(Membership.conversation_id, func.count(Membership.id))
        .filter(Membership.conversation_id.in_(list(ids)))
        .group_by(Membership.conversation_id)
    )
    return dict(rows.all())


def mine_json(user_id: int) -> list[dict]:
    """Every conversation the person is in, with unread counts: the sidebar."""
    rows = (
        db.session.query(Conversation, Membership)
        .join(Membership, Membership.conversation_id == Conversation.id)
        .filter(Membership.user_id == user_id)
        .all()
    )
    counts = unreads.counts(user_id)
    sizes = _member_counts(c.id for c, _ in rows)
    direct = [c.id for c, _ in rows if c.is_direct]
    members: dict[int, list[int]] = {}
    for cid, uid in db.session.query(Membership.conversation_id, Membership.user_id).filter(
        Membership.conversation_id.in_(direct)
    ):
        members.setdefault(cid, []).append(uid)
    out = []
    for conv, mine in rows:
        data = conversation_json(conv, mine, members.get(conv.id) if conv.is_direct else None, counts)
        data["member_count"] = sizes.get(conv.id, 0)
        out.append(data)
    return out


@bp.get("/conversations")
@login_required
def mine():
    return jsonify(conversations=mine_json(current_user.id))


@bp.get("/channels")
@login_required
def browse():
    """Every public channel, and the private ones the person is in."""
    q = (request.args.get("q") or "").strip().lower()
    mine_ids = select(Membership.conversation_id).filter_by(user_id=current_user.id)
    query = Conversation.query.filter(
        (Conversation.kind == "channel") | ((Conversation.kind == "private") & Conversation.id.in_(mine_ids))
    )
    if q:
        query = query.filter(Conversation.name.contains(q.lstrip("#")))
    if request.args.get("archived") != "1":
        query = query.filter(Conversation.archived_at.is_(None))
    convs = query.order_by(Conversation.name).limit(500).all()
    sizes = _member_counts(c.id for c in convs)
    mine = {m.conversation_id: m for m in Membership.query.filter_by(user_id=current_user.id)}
    rows = []
    for c in convs:
        data = conversation_json(c, mine.get(c.id))
        data["member_count"] = sizes.get(c.id, 0)
        rows.append(data)
    return jsonify(channels=rows)


@bp.post("/channels")
@login_required
def create():
    data = json_body()
    ids = channels.id_list(data["member_ids"]) if data.get("member_ids") else []
    conv = channels.create_channel(
        data.get("name"),
        data.get("purpose", ""),
        bool(data.get("private")),
        channel_type=data.get("channel_type") or "text",
        category_id=data.get("category_id"),
    )
    if ids:
        channels.add_members(conv, ids, announce=False)
    return jsonify(conversation=_json(conv, access.membership(conv.id))), 201


@bp.post("/dms")
@login_required
def open_dm():
    conv = channels.open_direct(json_body().get("user_ids"))
    return jsonify(conversation=_json(conv, access.membership(conv.id)))


@bp.get("/conversations/<int:conv_id>")
@login_required
def detail(conv_id):
    conv, mine = access.visible_conversation(conv_id)
    return jsonify(conversation=_json(conv, mine, unreads.counts(current_user.id)))


@bp.patch("/conversations/<int:conv_id>")
@login_required
def update(conv_id):
    conv, mine = access.visible_conversation(conv_id)
    data = json_body()
    texts = [f for f in ("topic", "purpose") if f in data]
    # Every check before any change, so a refused request changes nothing.
    if texts:
        access.member_conversation(conv_id)
        if conv.archived_at:
            refuse(_("This channel is archived."), 403)
    if "name" in data or "archived" in data:
        access.require_manage(conv, mine)
    if "name" in data:
        channels.rename(conv, data["name"])
    for field in texts:
        channels.set_text(conv, field, data[field])
    if "archived" in data:
        channels.archive(conv, bool(data["archived"]))
    if "slowmode" in data:
        channels.set_slowmode(conv, mine, data["slowmode"])
    if voice_channels.FIELDS & data.keys():
        voice_channels.update(conv, mine, data)
    return jsonify(conversation=_json(conv, access.membership(conv.id)))


@bp.post("/conversations/<int:conv_id>/join")
@login_required
def join(conv_id):
    conv, mine = access.visible_conversation(conv_id)
    if conv.kind != "channel":
        refuse(_("Only public channels can be joined. Ask someone in it to add you."), 403)
    if conv.archived_at:
        refuse(_("This channel is archived."), 403)
    if mine is None:
        channels.add_members(conv, [current_user.id])
    elif mine.hidden:
        mine.hidden = False
        db.session.commit()
        channels.conversation_event(conv, [current_user.id])
    return jsonify(conversation=_json(conv, access.membership(conv.id)))


@bp.post("/conversations/<int:conv_id>/leave")
@login_required
def leave(conv_id):
    conv, _mine = access.member_conversation(conv_id)
    if conv.is_direct:
        refuse(_("Direct messages can be closed, not left."))
    channels.remove_member(conv, current_user.id)
    return jsonify(ok=True)


@bp.get("/conversations/<int:conv_id>/members")
@login_required
def members(conv_id):
    access.visible_conversation(conv_id)
    rows = (
        db.session.query(User, Membership.role)
        .join(Membership, Membership.user_id == User.id)
        .filter(Membership.conversation_id == conv_id)
        .order_by(func.lower(func.coalesce(User.name, User.handle)))
        .all()
    )
    return jsonify(members=[dict(user_json(u), role=role) for u, role in rows])


@bp.post("/conversations/<int:conv_id>/members")
@login_required
def invite(conv_id):
    conv, _mine = access.writable_conversation(conv_id)
    if conv.is_direct:
        refuse(_("Start a new group message to add people."))
    ids = channels.id_list(json_body().get("user_ids"))
    if not ids:
        refuse(_("Choose who to add."))
    return jsonify(added=channels.add_members(conv, ids))


@bp.delete("/conversations/<int:conv_id>/members/<int:user_id>")
@login_required
def remove(conv_id, user_id):
    conv, mine = access.visible_conversation(conv_id)
    if user_id == current_user.id:
        refuse(_("Leave the channel instead."))
    access.require_manage(conv, mine)
    if conv.is_default:
        refuse(_("Everyone is in #%(name)s.") % {"name": conv.name})
    channels.remove_member(conv, user_id, by_self=False)
    return jsonify(ok=True)


@bp.patch("/conversations/<int:conv_id>/membership")
@login_required
def membership_settings(conv_id):
    from .models import NOTIFY_LEVELS

    conv, mine = access.member_conversation(conv_id)
    data = json_body()
    if data.get("notify") in NOTIFY_LEVELS:
        mine.notify = data["notify"]
    for flag in ("muted", "starred", "hidden"):
        if flag in data:
            setattr(mine, flag, bool(data[flag]))
    if "muted" in data:
        mine.muted_until = None
    if "mute_minutes" in data:
        minutes = bounded_int(data["mute_minutes"], 1, MAX_MUTE, N_("A mute"), " minutes")
        mine.muted, mine.muted_until = True, utcnow() + timedelta(minutes=minutes)
    db.session.commit()
    channels.conversation_event(conv, [current_user.id])
    return jsonify(conversation=_json(conv, mine))


@bp.post("/conversations/read")
@login_required
def read_all():
    """{conversation_ids}: each read to its newest message (Mark As Read on
    a category or the whole server)."""
    ids = id_list(json_body().get("conversation_ids"), N_("Say which conversations were read."))
    rows = Membership.query.filter(Membership.user_id == current_user.id, Membership.conversation_id.in_(ids))
    for mine in rows.all():
        conv = db.session.get(Conversation, mine.conversation_id)
        if conv.last_message_id and conv.last_message_id > mine.last_read_id:
            actions.mark_read(mine, conv.last_message_id)
    return jsonify(ok=True)


@bp.post("/conversations/<int:conv_id>/read")
@login_required
def read(conv_id):
    _conv, mine = access.member_conversation(conv_id)
    raw = json_body().get("message_id")
    if not isinstance(raw, int):
        refuse(_("Say which message was read."))
    actions.mark_read(mine, raw)
    return jsonify(ok=True)
