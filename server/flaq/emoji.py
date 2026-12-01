"""Custom emoji: images anyone can add and use as :name:, in messages and
reactions. Stored in the database as WebP, at most 128 pixels on a side;
animated images stay animated. Everyone is told of a change on the socket
("emoji.changed") and fetches the list again."""

import io
import json
import re
from functools import cache
from pathlib import Path

from flask import Blueprint, Response, abort, current_app, jsonify, request, url_for
from flask_login import current_user, login_required

from . import audit, events, permissions
from .i18n import _
from .models import CustomEmoji, db
from .models.base import iso
from .validation import refuse

bp = Blueprint("emoji", __name__)

NAME_RE = re.compile(r"^[a-z0-9_+-]{1,64}$")
EDGE = 128
MAX_BYTES = 5 * 1024 * 1024
MAX_FRAMES = 300


@cache
def standard_shortcodes(static_folder: str) -> frozenset[str]:
    """Every shortcode of the standard set, from the client's emoji.json."""
    path = Path(static_folder) / "emoji" / "emoji.json"
    groups = json.loads(path.read_text(encoding="utf-8"))["groups"]
    return frozenset(code for group in groups for entry in group[2] for code in entry[2])


def emoji_json(e: CustomEmoji) -> dict:
    stamp = int(e.created_at.timestamp())
    return {
        "name": e.name,
        "url": url_for("emoji.image", name=e.name, v=stamp),
        "user_id": e.user_id,
        "created_at": iso(e.created_at),
    }


def custom_emoji_json() -> list[dict]:
    """[{"name": ..., "url": ...}] for every custom emoji, by name."""
    return [emoji_json(e) for e in CustomEmoji.query.order_by(CustomEmoji.name).all()]


def clean_name(raw) -> str:
    name = (raw or "").strip().strip(":").lower() if isinstance(raw, str) else ""
    if not name:
        refuse(_("Give the emoji a name."))
    if not NAME_RE.match(name):
        refuse(_("Emoji names use lower-case letters, numbers, _, + and -, up to 64 characters."))
    if name in standard_shortcodes(current_app.static_folder):
        refuse(_(":%(name)s: is already a standard emoji. Choose another name.") % {"name": name})
    if db.session.get(CustomEmoji, name) is not None:
        refuse(_("There is already a custom emoji called :%(name)s:.") % {"name": name})
    return name


def _frames(img, edge: int):
    """Each frame of an animated image, scaled to fit, with its duration."""
    from PIL import Image, ImageSequence

    frames, durations = [], []
    for frame in ImageSequence.Iterator(img):
        if len(frames) == MAX_FRAMES:
            break
        copy = frame.convert("RGBA")
        copy.thumbnail((edge, edge), Image.LANCZOS)
        frames.append(copy)
        durations.append(frame.info.get("duration", img.info.get("duration", 100)) or 100)
    return frames, durations


def to_webp(data: bytes, edge: int = EDGE) -> bytes:
    """The image scaled to fit `edge`, as WebP: animated if the original is."""
    from PIL import Image, ImageOps, UnidentifiedImageError

    try:
        img = Image.open(io.BytesIO(data))
        img.load()
    except (UnidentifiedImageError, OSError, Image.DecompressionBombError):
        refuse(_("That is not an image Flaq can read. Try a PNG, JPEG, GIF or WebP."))
    out = io.BytesIO()
    if getattr(img, "is_animated", False):
        frames, durations = _frames(img, edge)
        frames[0].save(
            out, "WEBP", save_all=True, append_images=frames[1:], duration=durations, loop=0, quality=90
        )
    else:
        img = ImageOps.exif_transpose(img).convert("RGBA")
        img.thumbnail((edge, edge), Image.LANCZOS)
        img.save(out, "WEBP", quality=90)
    return out.getvalue()


def _changed() -> None:
    events.publish(None, {"type": "emoji.changed"})


@bp.get("/api/v1/emoji")
@login_required
def listing():
    return jsonify(emoji=custom_emoji_json())


@bp.post("/api/v1/emoji")
@login_required
def create():
    """multipart/form-data: "name" and "image"."""
    name = clean_name(request.form.get("name"))
    upload = request.files.get("image")
    if upload is None:
        refuse(_("Choose an image for the emoji."))
    data = upload.stream.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        refuse(_("Emoji images are limited to %(mb)s MB.") % {"mb": MAX_BYTES // (1024 * 1024)}, 413)
    e = CustomEmoji(name=name, image=to_webp(data), mime="image/webp", user_id=current_user.id)
    db.session.add(e)
    audit.record("emoji.create", "emoji", name=name)
    db.session.commit()
    _changed()
    return jsonify(emoji=emoji_json(e)), 201


@bp.delete("/api/v1/emoji/<name>")
@login_required
def delete(name):
    e = db.session.get(CustomEmoji, name)
    if e is None:
        refuse(_("That emoji does not exist."), 404)
    if e.user_id != current_user.id and not permissions.can(current_user, None, "manage_emoji"):
        refuse(_("Only the person who added this emoji, or an admin, can remove it."), 403)
    db.session.delete(e)
    audit.record("emoji.delete", "emoji", name=name)
    db.session.commit()
    _changed()
    return jsonify(ok=True)


@bp.get("/emoji/<name>")
@login_required
def image(name):
    e = db.session.get(CustomEmoji, name)
    if e is None:
        abort(404)
    resp = Response(e.image, mimetype=e.mime)
    # The URL carries the time it was added, so a name reused later is a new URL.
    resp.headers["Cache-Control"] = "private, max-age=31536000, immutable"
    return resp
