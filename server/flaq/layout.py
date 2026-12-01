"""/api/v1 routes for how the sidebar lays channels out: categories, and the
order of channels in and outside them. Everyone reads it; admins change it.
Every change is published as `layout.changed`, and each app fetches the
layout again, which lists only the channels its person may see.
"""

from flask import Blueprint, jsonify
from flask_login import current_user, login_required
from sqlalchemy import func

from . import events, permissions
from .i18n import _
from .models import Category, Conversation, Membership, db
from .validation import json_body, refuse

bp = Blueprint("layout", __name__, url_prefix="/api/v1")

MAX_CATEGORIES = 100


def category_json(c: Category) -> dict:
    from .models import Overwrite
    from .serialize import overwrite_json

    rows = Overwrite.query.filter_by(category_id=c.id)
    return {
        "id": c.id,
        "name": c.name,
        "position": c.position,
        "overwrites": [overwrite_json(o) for o in rows],
    }


def categories_json() -> list[dict]:
    return [category_json(c) for c in Category.query.order_by(Category.position, Category.id)]


def layout_json(user_id: int) -> dict:
    """The categories, and where each channel this person may see sits."""
    mine = db.session.query(Membership.conversation_id).filter(Membership.user_id == user_id)
    seen = Conversation.query.filter(
        Conversation.kind.in_(("channel", "private")),
        (Conversation.kind == "channel") | Conversation.id.in_(mine),
    )
    channels = [{"id": c.id, "category_id": c.category_id, "position": c.position} for c in seen]
    return {"categories": categories_json(), "channels": channels}


def _admin() -> None:
    if not permissions.can(current_user, None, "manage_channels"):
        refuse(_("You need Manage Channels to arrange the channels."), 403)


def _changed() -> None:
    db.session.commit()
    events.publish(None, {"type": "layout.changed"})
    # A channel moved into a category takes on its overwrites.
    permissions.sync()


def _name(raw) -> str:
    name = raw.strip() if isinstance(raw, str) else ""
    if not name or len(name) > 100:
        refuse(_("Give the category a name of up to 100 characters."))
    return name


def _category(category_id: int) -> Category:
    c = db.session.get(Category, category_id)
    if c is None:
        refuse(_("That category does not exist."), 404)
    return c


@bp.get("/layout")
@login_required
def layout():
    return jsonify(layout_json(current_user.id))


@bp.post("/categories")
@login_required
def create():
    _admin()
    name = _name(json_body().get("name"))
    if Category.query.count() >= MAX_CATEGORIES:
        refuse(_("A server has at most %(n)d categories.") % {"n": MAX_CATEGORIES})
    last = db.session.query(func.max(Category.position)).scalar()
    c = Category(name=name, position=(last or 0) + 1)
    db.session.add(c)
    _changed()
    return jsonify(category=category_json(c)), 201


@bp.patch("/categories/<int:category_id>")
@login_required
def rename(category_id):
    _admin()
    c = _category(category_id)
    c.name = _name(json_body().get("name"))
    _changed()
    return jsonify(category=category_json(c))


@bp.delete("/categories/<int:category_id>")
@login_required
def delete(category_id):
    """Its channels stay, outside any category."""
    _admin()
    c = _category(category_id)
    Conversation.query.filter_by(category_id=c.id).update({"category_id": None})
    db.session.delete(c)
    _changed()
    return jsonify(ok=True)


def _ids(raw, what: str) -> list[int]:
    if not isinstance(raw, list) or not all(type(i) is int for i in raw):
        refuse(_("Send the %(what)s as a list of ids.") % {"what": what})
    return raw


@bp.put("/layout")
@login_required
def arrange():
    """{categories: [{id, channel_ids}], uncategorized: [channel ids]}: the
    categories in this order, each with its channels in order, and the
    channels outside any. A channel left out keeps its place."""
    _admin()
    data = json_body()
    groups = data.get("categories") or []
    if not isinstance(groups, list) or not all(isinstance(g, dict) for g in groups):
        refuse(_("Send the categories as a list."))
    placed: list[tuple[int | None, list[int]]] = [(None, _ids(data.get("uncategorized") or [], "channels"))]
    for position, group in enumerate(groups, start=1):
        c = _category(group.get("id"))
        c.position = position
        placed.append((c.id, _ids(group.get("channel_ids") or [], "channels")))
    channels = {c.id: c for c in Conversation.query.filter(Conversation.kind.in_(("channel", "private")))}
    for category_id, ids in placed:
        for position, cid in enumerate(ids, start=1):
            if cid not in channels:
                refuse(_("That channel does not exist."), 404)
            channels[cid].category_id, channels[cid].position = category_id, position
    _changed()
    return jsonify(layout_json(current_user.id))
