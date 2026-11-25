"""Uploading and serving files, encrypted at rest (``storage.py``).

An upload is stored first and attached when the message that carries it is
sent (``messaging.post``'s file_ids); one never sent is pruned by the worker,
or removed at once when its uploader takes it out of the composer. Downloads
honor Range, so video seeks and resumed downloads read only the chunks they
need. Only types a browser can't run as a page are served inline, and every
file is served under a sandboxing Content-Security-Policy.
"""

import mimetypes
import re
from urllib.parse import quote

from flask import Blueprint, Response, abort, current_app, jsonify, request, stream_with_context
from flask_login import current_user, login_required

from . import access, storage, thumbs
from .models import File, db, int_setting
from .serialize import file_json
from .validation import refuse

bp = Blueprint("files", __name__)

INLINE = re.compile(r"^(image/(png|jpeg|gif|webp|avif|bmp)|video/.+|audio/.+|application/pdf|text/plain)$")
RANGE_RE = re.compile(r"^bytes=(\d*)-(\d*)$")
# Control characters, path separators, and the bidirectional overrides that
# can make "gnp.exe" read as "exe.png".
UNSAFE_NAME = re.compile(r"[\x00-\x1f\x7f/\\‪-‮⁦-⁩]+")
SANDBOX = "default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'; sandbox"
MULTIPART_SLACK = 64 * 1024  # room for the multipart headers around the file


def _kind(mime: str) -> str:
    if mime.startswith("image/") and mime != "image/svg+xml":
        return "image"
    return next((k for k in ("video", "audio") if mime.startswith(k + "/")), "file")


def clean_filename(raw: str | None) -> str:
    """The last path part, without control characters or separators. A name
    of only dots would read as a directory in the download URL."""
    base = (raw or "").rsplit("/", 1)[-1].rsplit("\\", 1)[-1]
    name = UNSAFE_NAME.sub("_", base).strip()
    if not name.strip("."):
        name = "file"
    return name[-200:]


def _limit_bytes() -> int:
    return int_setting("max_upload_mb", current_app.config["MAX_UPLOAD_MB"]) * 1024 * 1024


def _too_large(limit: int):
    refuse(f"Files are limited to {limit // (1024 * 1024):,} MB on this server.", 413)


def _mime(upload, name: str) -> str:
    mime = (upload.mimetype or "").lower()[:120]
    if not mime or mime == "application/octet-stream":
        mime = mimetypes.guess_type(name)[0] or "application/octet-stream"
    return mime


@bp.post("/api/v1/files")
@login_required
def upload():
    """multipart/form-data with one "file". Returns the file, not yet sent."""
    limit, user_id = _limit_bytes(), current_user.id
    if (request.content_length or 0) > limit + MULTIPART_SLACK:
        _too_large(limit)  # before reading a byte of it
    # Hold no read transaction through the slow part: SQLite can't turn a
    # snapshot that another upload has since written past into a write.
    db.session.rollback()
    upload = request.files.get("file")
    if upload is None:
        refuse("Choose a file to upload.")
    name = clean_filename(upload.filename)
    mime, key = _mime(upload, name), storage.new_key()
    try:
        size = storage.write(upload.stream, key, limit=limit)
    except ValueError:
        _too_large(limit)
    f = File(user_id=user_id, name=name, mime=mime, size=size, kind=_kind(mime), storage_key=key)
    if f.kind == "image":
        thumbs.describe(f)
    db.session.add(f)
    db.session.commit()
    return jsonify(file=file_json(f)), 201


@bp.delete("/api/v1/files/<int:file_id>")
@login_required
def discard(file_id):
    """Take back an upload that hasn't been sent: removed from the composer."""
    f = db.session.get(File, file_id)
    if f is None or f.user_id != current_user.id:
        refuse("That file is gone.", 404)
    if f.message_id is not None:
        refuse("That file was sent. Delete the message to remove it.", 409)
    key = f.storage_key
    db.session.delete(f)
    db.session.commit()
    storage.delete(key)
    return jsonify(ok=True)


def _readable(file_id: int) -> File:
    f = db.session.get(File, file_id)
    if f is None:
        abort(404)
    if f.conversation_id is None:
        if f.user_id != current_user.id:
            abort(404)
    else:
        access.visible_conversation(f.conversation_id)
    return f


class Unsatisfiable(Exception):
    """A Range wholly past the end of the file."""


def _range(size: int) -> tuple[int, int] | None:
    """The one byte range asked for, or None for the whole file. Anything
    this doesn't understand (several ranges, other units) gets the whole
    file, as RFC 9110 allows; a range past the end is refused with 416."""
    match = RANGE_RE.match(request.headers.get("Range", ""))
    if not match or size == 0 or match.groups() == ("", ""):
        return None
    first, last = match.groups()
    if first == "":
        start, end = max(size - int(last), 0), size - 1
    else:
        start, end = int(first), min(int(last) if last else size - 1, size - 1)
    if start > end or start >= size:
        raise Unsatisfiable
    return start, end


def _disposition(mime: str, filename: str) -> str:
    inline = INLINE.match(mime) and request.args.get("download") != "1"
    return f"{'inline' if inline else 'attachment'}; filename*=UTF-8''{quote(filename)}"


@bp.get("/files/<int:file_id>/<path:name>")
@login_required
def download(file_id, name):
    f = _readable(file_id)
    key, size, mime, filename = f.storage_key, f.size, f.mime, f.name
    db.session.close()  # a long download must not hold a database connection
    if not storage.exists(key):
        abort(404)
    try:
        span = _range(size)
    except Unsatisfiable:
        return Response(status=416, headers={"Content-Range": f"bytes */{size}"})
    start, end = span or (0, size - 1)
    body = stream_with_context(storage.read(key, size, start, end))
    resp = Response(body, status=206 if span else 200, mimetype=mime)
    resp.headers["Accept-Ranges"] = "bytes"
    resp.headers["Content-Length"] = str(max(end - start + 1, 0))
    if span:
        resp.headers["Content-Range"] = f"bytes {start}-{end}/{size}"
    resp.headers["Content-Disposition"] = _disposition(mime, filename)
    resp.headers["Content-Security-Policy"] = SANDBOX
    resp.headers["Cache-Control"] = "private, max-age=86400"
    return resp


@bp.get("/thumbs/<int:file_id>")
@login_required
def thumbnail(file_id):
    f = _readable(file_id)
    if not f.has_thumb or not storage.exists(f.storage_key, ".thumb"):
        abort(404)
    data = storage.read_all(f.storage_key, thumbs.thumb_size(f), ".thumb")
    resp = Response(data, mimetype="image/webp")
    resp.headers["Content-Security-Policy"] = SANDBOX
    resp.headers["Cache-Control"] = "private, max-age=31536000, immutable"
    return resp


@bp.get("/api/v1/conversations/<int:conv_id>/files")
@login_required
def listing(conv_id):
    """The files sent in a conversation, newest first; ?before=<id> pages back."""
    access.visible_conversation(conv_id)
    limit = max(1, min(request.args.get("limit", 100, type=int), 200))
    rows = File.query.filter(File.conversation_id == conv_id, File.message_id.isnot(None))
    before = request.args.get("before", type=int)
    if before:
        rows = rows.filter(File.id < before)
    rows = rows.order_by(File.id.desc()).limit(limit + 1).all()
    return jsonify(files=[file_json(f) for f in rows[:limit]], more=len(rows) > limit)
