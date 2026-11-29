"""Uploading and serving files, which arrive sealed by the sender's app.

A file is encrypted in the app before upload (docs/ENCRYPTION.md); its name,
type, preview and key travel in the encrypted message that carries it. The
server keeps the blob, its size, and the kind the app declared, which is all
it needs for the search filters. An upload is stored first and attached when
the message that carries it is sent (``messaging.post``'s file_ids); one never
sent is pruned by the worker, or removed at once when its uploader takes it
out of the composer. Downloads honor Range, so a large file resumes.
"""

import re

from flask import Blueprint, Response, abort, current_app, jsonify, request, stream_with_context
from flask_login import current_user, login_required

from . import access, storage
from .i18n import _
from .models import File, Message, db, int_setting
from .serialize import file_json, message_json
from .validation import refuse

bp = Blueprint("files", __name__)

KINDS = ("image", "video", "audio", "file")
RANGE_RE = re.compile(r"^bytes=(\d*)-(\d*)$")
SANDBOX = "default-src 'none'; sandbox"
MULTIPART_SLACK = 64 * 1024  # room for the multipart headers around the file


def _limit_bytes() -> int:
    # The sealed blob is a little larger than the file: 16 bytes a 64 KiB chunk.
    mb = int_setting("max_upload_mb", current_app.config["MAX_UPLOAD_MB"])
    return mb * 1024 * 1024 + (mb * 16 * 16 + 64)


def _too_large():
    mb = int_setting("max_upload_mb", current_app.config["MAX_UPLOAD_MB"])
    refuse(_("Files are limited to %(mb)s MB on this server.") % {"mb": f"{mb:,}"}, 413)


@bp.post("/api/v1/files")
@login_required
def upload():
    """multipart/form-data: the sealed "file", and its "kind". Returns the
    file, not yet sent."""
    limit, user_id = _limit_bytes(), current_user.id
    if (request.content_length or 0) > limit + MULTIPART_SLACK:
        _too_large()  # before reading a byte of it
    # Hold no read transaction through the slow part: SQLite can't turn a
    # snapshot that another upload has since written past into a write.
    db.session.rollback()
    upload = request.files.get("file")
    if upload is None:
        refuse(_("Choose a file to upload."))
    kind = request.form.get("kind") if request.form.get("kind") in KINDS else "file"
    key = storage.new_key()
    try:
        size = storage.write(upload.stream, key, limit=limit)
    except ValueError:
        _too_large()
    f = File(user_id=user_id, size=size, kind=kind, storage_key=key)
    db.session.add(f)
    db.session.commit()
    return jsonify(file=file_json(f)), 201


@bp.delete("/api/v1/files/<int:file_id>")
@login_required
def discard(file_id):
    """Take back an upload that hasn't been sent: removed from the composer."""
    f = db.session.get(File, file_id)
    if f is None or f.user_id != current_user.id:
        refuse(_("That file is gone."), 404)
    if f.message_id is not None:
        refuse(_("That file was sent. Delete the message to remove it."), 409)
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


@bp.get("/files/<int:file_id>")
@login_required
def download(file_id):
    """The sealed blob. The app decrypts it; to a browser it is opaque bytes."""
    f = _readable(file_id)
    key, size = f.storage_key, f.size
    db.session.close()  # a long download must not hold a database connection
    if not storage.exists(key):
        abort(404)
    try:
        span = _range(size)
    except Unsatisfiable:
        return Response(status=416, headers={"Content-Range": f"bytes */{size}"})
    start, end = span or (0, size - 1)
    resp = Response(stream_with_context(storage.read(key, start, end)), status=206 if span else 200)
    resp.mimetype = "application/octet-stream"
    resp.headers["Accept-Ranges"] = "bytes"
    resp.headers["Content-Length"] = str(max(end - start + 1, 0))
    if span:
        resp.headers["Content-Range"] = f"bytes {start}-{end}/{size}"
    resp.headers["Content-Disposition"] = "attachment"
    resp.headers["Content-Security-Policy"] = SANDBOX
    resp.headers["Cache-Control"] = "private, max-age=31536000, immutable"
    return resp


@bp.get("/api/v1/conversations/<int:conv_id>/files")
@login_required
def listing(conv_id):
    """The messages with files in a conversation, newest first, so the app can
    open the files' names and keys; ?before=<message id> pages back."""
    access.visible_conversation(conv_id)
    limit = max(1, min(request.args.get("limit", 50, type=int), 100))
    with_files = db.session.query(File.message_id).filter(File.conversation_id == conv_id)
    rows = Message.query.filter(Message.id.in_(with_files), Message.deleted_at.is_(None))
    before = request.args.get("before", type=int)
    if before:
        rows = rows.filter(Message.id < before)
    rows = rows.order_by(Message.id.desc()).limit(limit + 1).all()
    return jsonify(messages=[message_json(m) for m in rows[:limit]], more=len(rows) > limit)
