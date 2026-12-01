"""Stickers: the server's own pictures, sent on their own as a message, as
Discord's are. Anyone may add one; whoever added it, or someone with Manage
Emoji, removes it. Stored as WebP, at most 320 pixels on a side, animated
ones animated. The pictures are the server's, like custom emoji; which one a
message sends is sealed in it (docs/ENCRYPTION.md#messages). Everyone is told
of a change on the socket ("stickers.changed")."""

from flask import Blueprint, Response, abort, jsonify, request, url_for
from flask_login import current_user, login_required

from . import events, permissions
from .emoji import MAX_BYTES, to_webp
from .i18n import _
from .models import Sticker, db
from .validation import refuse

bp = Blueprint("stickers", __name__)

EDGE = 320


def sticker_json(s: Sticker) -> dict:
    stamp = int(s.created_at.timestamp())
    return {
        "id": s.id,
        "name": s.name,
        "url": url_for("stickers.image", sticker_id=s.id, v=stamp),
        "user_id": s.user_id,
    }


def stickers_json() -> list[dict]:
    return [sticker_json(s) for s in Sticker.query.order_by(Sticker.name, Sticker.id).all()]


def _changed() -> None:
    events.publish(None, {"type": "stickers.changed"})


@bp.get("/api/v1/stickers")
@login_required
def listing():
    return jsonify(stickers=stickers_json())


@bp.post("/api/v1/stickers")
@login_required
def create():
    """multipart/form-data: "name" and "image"."""
    name = " ".join((request.form.get("name") or "").split())
    if not 2 <= len(name) <= 30:
        refuse(_("Give the sticker a name of 2 to 30 characters."))
    upload = request.files.get("image")
    if upload is None:
        refuse(_("Choose an image for the sticker."))
    data = upload.stream.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        refuse(_("Sticker images are limited to %(mb)s MB.") % {"mb": MAX_BYTES // (1024 * 1024)}, 413)
    s = Sticker(name=name, image=to_webp(data, EDGE), mime="image/webp", user_id=current_user.id)
    db.session.add(s)
    db.session.commit()
    _changed()
    return jsonify(sticker=sticker_json(s)), 201


@bp.delete("/api/v1/stickers/<int:sticker_id>")
@login_required
def delete(sticker_id):
    s = db.session.get(Sticker, sticker_id)
    if s is None:
        refuse(_("That sticker does not exist."), 404)
    if s.user_id != current_user.id and not permissions.can(current_user, None, "manage_emoji"):
        refuse(_("Only the person who added this sticker, or an admin, can remove it."), 403)
    db.session.delete(s)
    db.session.commit()
    _changed()
    return jsonify(ok=True)


@bp.get("/stickers/<int:sticker_id>")
@login_required
def image(sticker_id):
    s = db.session.get(Sticker, sticker_id)
    if s is None:
        abort(404)
    resp = Response(s.image, mimetype=s.mime)
    resp.headers["Cache-Control"] = "private, max-age=31536000, immutable"
    return resp
