"""/api/v1 routes about people: the directory, profiles, avatars, status
and presence."""

import io

from flask import Blueprint, Response, abort, jsonify, request
from flask_login import current_user, login_required

from . import account, people_status
from .i18n import _
from .models import User, db
from .realtime import presence_map
from .serialize import me_json, user_json
from .validation import json_body, refuse

bp = Blueprint("people", __name__, url_prefix="/api/v1")

AVATAR_SIZE = 256
MAX_AVATAR_BYTES = 10 * 1024 * 1024


@bp.get("/me")
@login_required
def me():
    return jsonify(user=me_json(current_user))


@bp.patch("/me")
@login_required
def update_me():
    return jsonify(user=me_json(account.apply_settings(json_body())))


@bp.put("/me/status")
@login_required
def status():
    data = json_body()
    minutes = data.get("minutes")
    if minutes is not None and (not isinstance(minutes, int) or minutes < 0):
        refuse(_("Choose when the status clears."))
    user = people_status.set_status(str(data.get("emoji") or ""), str(data.get("text") or ""), minutes)
    return jsonify(user=me_json(user))


@bp.put("/me/away")
@login_required
def away():
    return jsonify(user=me_json(people_status.set_away(bool(json_body().get("away")))))


@bp.put("/me/dnd")
@login_required
def dnd():
    minutes = json_body().get("minutes")
    if minutes is not None and not isinstance(minutes, int):
        refuse(_("Choose for how long."))
    return jsonify(user=me_json(people_status.set_dnd(minutes)))


@bp.get("/users")
@login_required
def directory():
    query = User.query
    if request.args.get("deactivated") != "1":
        query = query.filter(User.is_active.is_(True))
    return jsonify(users=[user_json(u) for u in query.order_by(User.id).all()])


@bp.get("/users/<int:user_id>")
@login_required
def profile(user_id):
    return jsonify(user=user_json(db.get_or_404(User, user_id)))


@bp.get("/presence")
@login_required
def presence():
    return jsonify(presence_map())


@bp.get("/users/<int:user_id>/avatar")
@login_required
def avatar(user_id):
    user = db.get_or_404(User, user_id)
    if not user.avatar:
        abort(404)
    resp = Response(user.avatar, mimetype="image/webp")
    resp.headers["Cache-Control"] = "private, max-age=31536000, immutable"
    return resp


def uploaded_image() -> bytes:
    """The request's image ("file"), up to 10 MB, as a square WebP."""
    upload = request.files.get("file")
    data = upload.read(MAX_AVATAR_BYTES + 1) if upload else b""
    if not data or len(data) > MAX_AVATAR_BYTES:
        refuse(_("Choose an image of up to 10 MB."))
    return square_webp(data)


def square_webp(data: bytes, size: int = AVATAR_SIZE) -> bytes:
    """The middle square of an image, at size pixels, as WebP."""
    from PIL import Image, ImageOps, UnidentifiedImageError

    try:
        img = ImageOps.exif_transpose(Image.open(io.BytesIO(data)))
    except (UnidentifiedImageError, OSError, Image.DecompressionBombError):
        refuse(_("That is not an image Flaq can read. Try a PNG, JPEG, GIF or WebP."))
    img = ImageOps.fit(img.convert("RGBA"), (size, size), Image.LANCZOS)
    out = io.BytesIO()
    img.save(out, "WEBP", quality=88)
    return out.getvalue()


@bp.route("/me/avatar", methods=["POST", "DELETE"])
@login_required
def set_avatar():
    user = current_user._get_current_object()
    if request.method == "DELETE":
        user.avatar = None
    else:
        user.avatar = uploaded_image()
    user.avatar_version += 1
    db.session.commit()
    people_status.publish_user(user)
    return jsonify(user=me_json(user))
