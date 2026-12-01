"""Sealed after the fact: a message's link previews, and a webhook's
message (docs/ENCRYPTION.md#messages).

The author's app sends a message at once and seals its link previews apart
when they are made (`embed_cipher`), so they neither hold the message up
nor mark it edited; removing one seals the rest again. A webhook's message
arrives sealed by the server for each member (webhooks.py); the first
member's app to open it seals it again under the conversation's key, and the
server then drops what it sealed and the wrapped keys, keeping only the
webhook's name. A message from before that came in plain is sealed the same
way, and its text forgotten.
"""

import json

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import access, messaging
from .i18n import _
from .models import Message, WebhookKey, db
from .validation import json_body, refuse

bp = Blueprint("previews", __name__, url_prefix="/api/v1")


@bp.put("/messages/<int:msg_id>/embeds")
@login_required
def embeds(msg_id):
    """{cipher, embed_file_ids}: the previews sealed, from the author; a
    null cipher takes them all away."""
    msg, conv, _mine = access.visible_message(msg_id)
    if msg.user_id != current_user.id or msg.deleted_at is not None:
        refuse(_("Only its author can change a message's previews."), 403)
    data = json_body()
    msg.embed_cipher = messaging.clean_cipher(data["cipher"], conv) if data.get("cipher") else None
    messaging._attach(msg, conv, data.get("embed_file_ids"), "embed_links")
    db.session.commit()
    messaging.updated(msg)
    return jsonify(ok=True)


@bp.post("/messages/<int:msg_id>/seal")
@login_required
def seal(msg_id):
    """{cipher, tokens}: a webhook's message, sealed by a member's app; the
    first one counts, and the text the server held goes."""
    msg, conv, mine = access.visible_message(msg_id)
    if mine is None or msg.kind != "webhook":
        refuse(_("Only a webhook's message is sealed after the fact."), 400)
    data = json_body()
    cipher = messaging.clean_cipher(data.get("cipher"), conv)
    said = json.loads(msg.event or "{}")
    kept = json.dumps({"webhook": said.get("webhook") or {}})
    # One statement, so two apps sealing at once can't both win.
    won = Message.query.filter_by(id=msg.id, cipher=None).update(
        {"cipher": cipher, "sealed_by": current_user.id, "event": kept, "text": ""}, synchronize_session=False
    )
    if not won:
        db.session.rollback()
        return jsonify(ok=True, sealed=False)
    WebhookKey.query.filter_by(message_id=msg.id).delete()
    db.session.refresh(msg)
    messaging.index(msg, messaging.clean_tokens(data.get("tokens")))
    db.session.commit()
    messaging.updated(msg)
    return jsonify(ok=True, sealed=True)
