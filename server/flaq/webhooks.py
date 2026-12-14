"""Incoming webhooks (docs/API.md#webhooks): a channel's address that a
service posts to, Discord's or Slack's way, as a name of its choosing.

The service sends its text in plain, so the server reads it once, in
memory, and seals it at once for the channel's members (webhook_crypto.py):
nothing of it is stored or sent on in plain. The first member's app to open
it seals it again as a message of its own (previews.py). No conversation key
ever reaches the server. Manage Webhooks in the channel makes, lists and
deletes them.
"""

import json
import time
from collections import defaultdict, deque

from flask import Blueprint, jsonify, request
from flask_login import current_user, login_required
from sqlalchemy import or_

from . import access, audit, epochs, gates, permissions, webhook_crypto
from .i18n import _
from .models import Conversation, Message, User, Webhook, WebhookKey, db, utcnow
from .models.base import iso
from .templating import server_address
from .validation import json_body, refuse

bp = Blueprint("webhooks", __name__)

MAX_TEXT = 2000
MAX_EMBEDS = 10
PER_MINUTE = 30
_recent: dict[int, deque] = defaultdict(deque)


def webhook_json(w: Webhook, with_url: bool = False) -> dict:
    data = {"id": w.id, "conversation_id": w.conversation_id, "name": w.name, "created_at": iso(w.created_at)}
    if with_url:
        data["url"] = f"{server_address()}/api/webhooks/{w.id}/{w.token}"
    return data


def _manager(conv_id: int) -> Conversation:
    conv, _mine = access.visible_conversation(conv_id)
    if not conv.is_channel or not permissions.can(current_user, conv, "manage_webhooks"):
        refuse(_("You need Manage Webhooks in this channel."), 403)
    return conv


@bp.get("/api/v1/conversations/<int:conv_id>/webhooks")
@login_required
def listing(conv_id):
    _manager(conv_id)
    rows = Webhook.query.filter_by(conversation_id=conv_id).order_by(Webhook.id)
    return jsonify(webhooks=[webhook_json(w, with_url=True) for w in rows])


@bp.post("/api/v1/conversations/<int:conv_id>/webhooks")
@login_required
def create(conv_id):
    """{name}: a webhook, with the address to post to."""
    _manager(conv_id)
    name = str(json_body().get("name") or "").strip()[:80] or _("Webhook")
    hook = Webhook(conversation_id=conv_id, name=name, created_by=current_user.id)
    db.session.add(hook)
    db.session.flush()
    audit.record("webhook.create", "channel", conv_id, name=name)
    db.session.commit()
    return jsonify(webhook=webhook_json(hook, with_url=True)), 201


@bp.delete("/api/v1/webhooks/<int:hook_id>")
@login_required
def delete(hook_id):
    hook = db.get_or_404(Webhook, hook_id)
    _manager(hook.conversation_id)
    audit.record("webhook.delete", "channel", hook.conversation_id, name=hook.name)
    db.session.delete(hook)
    db.session.commit()
    return jsonify(ok=True)


def _embeds(raw) -> list[dict]:
    """Discord's embeds, the fields an app draws, as plain text."""
    out = []
    for e in (raw if isinstance(raw, list) else [])[:MAX_EMBEDS]:
        if not isinstance(e, dict):
            continue
        fields = [
            {
                "name": str(f.get("name") or "")[:256],
                "value": str(f.get("value") or "")[:1024],
                "inline": bool(f.get("inline")),
            }
            for f in (e.get("fields") or [])[:25]
            if isinstance(f, dict)
        ]
        footer = e.get("footer")
        out.append(
            {
                "title": str(e.get("title") or "")[:256],
                "description": str(e.get("description") or "")[:4096],
                "url": str(e.get("url") or "")[:2000],
                "color": e.get("color") if type(e.get("color")) is int else None,
                "fields": fields,
                "footer": str((footer or {}).get("text") or "")[:2048] if isinstance(footer, dict) else "",
            }
        )
    return out


def _seal(msg: Message, said: dict) -> None:
    """The words sealed for the members who have an identity, the key
    wrapped for each; only the webhook's name stays readable."""
    versions = epochs.recipients(msg.conversation_id)
    rows = db.session.query(User.id, User.public_key, User.kem_key).filter(User.id.in_(versions))
    keys = {uid: (public_key, kem_key) for uid, public_key, kem_key in rows}
    members = {uid: (version, *keys[uid]) for uid, version in versions.items()}
    sealed, wrapped = webhook_crypto.seal(said, msg.conversation_id, msg.id, members)
    msg.event = json.dumps({"webhook": said["webhook"], "sealed": sealed})
    db.session.add_all(
        WebhookKey(message_id=msg.id, user_id=uid, wrapped=json.dumps(w)) for uid, w in wrapped.items()
    )


def forget(msg: Message) -> None:
    """A deleted webhook's message: only the webhook's name stays."""
    if msg.kind != "webhook":
        return
    said = json.loads(msg.event or "{}")
    msg.text, msg.event = "", json.dumps({"webhook": said.get("webhook") or {}})
    WebhookKey.query.filter_by(message_id=msg.id).delete()


def seal_plain() -> None:
    """Webhooks' messages kept in plain before 1.0.0-beta.6, which sealed
    them as they arrived, and not yet sealed by a member's app: sealed now as
    a new one is, their plain words gone (deleted ones simply forgotten). A
    conversation whose members have no identity yet gets a key for nobody."""
    plain = Message.query.filter(
        Message.kind == "webhook",
        Message.cipher.is_(None),
        or_(Message.text != "", Message.event.contains('"content"')),
    )
    for msg in plain.all():
        said = json.loads(msg.event or "{}")
        if msg.deleted_at is not None:
            forget(msg)
        elif "sealed" not in said:
            hook = said.get("webhook") or {"id": None, "name": "Webhook"}
            content = said.get("content") if isinstance(said.get("content"), str) else msg.text
            _seal(msg, {"webhook": hook, "content": content, "embeds": said.get("embeds") or []})
            msg.text = ""
    db.session.commit()


def _too_fast(hook_id: int) -> bool:
    now, seen = time.monotonic(), _recent[hook_id]
    while seen and now - seen[0] > 60:
        seen.popleft()
    if len(seen) >= PER_MINUTE:
        return True
    seen.append(now)
    return False


@bp.post("/api/webhooks/<int:hook_id>/<token>")
def execute(hook_id, token):
    """Discord's {content, username, embeds} or Slack's {text}."""
    hook = db.session.get(Webhook, hook_id)
    if hook is None or not token or hook.token != token:
        refuse(_("Unknown webhook."), 404)
    if _too_fast(hook.id):
        refuse(_("Too many messages. Slow down."), 429)
    data = request.get_json(silent=True) or {}
    content = str(data.get("content") or data.get("text") or "")[:MAX_TEXT]
    embeds = _embeds(data.get("embeds"))
    if not content.strip() and not embeds:
        refuse(_("Send content or embeds."))
    name = str(data.get("username") or hook.name).strip()[:80] or hook.name
    conv = db.session.get(Conversation, hook.conversation_id)
    said = {"webhook": {"id": hook.id, "name": name}, "content": content, "embeds": embeds}
    msg = Message(conversation_id=conv.id, kind="webhook", created_at=utcnow())
    db.session.add(msg)
    db.session.flush()
    _seal(msg, said)
    conv.last_message_id, conv.last_message_at = msg.id, msg.created_at
    db.session.commit()
    from .serialize import message_json

    gates.publish(msg, {"type": "message.new", "message": message_json(msg)})
    return ("", 204) if request.args.get("wait") != "true" else jsonify(message=message_json(msg))
