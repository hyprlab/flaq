"""AutoMod, as far as end-to-end encryption allows (docs/API.md#automod).

An admin with Manage Server writes rules: keywords, links (none, or only
some domains), and a limit on how many people one message may mention. The
server can't read messages, so keyword and link rules go to every app in
the bootstrap: the sender's app refuses a message that breaks one, and a
reader's app folds away one that slipped through. The mention limit the
server enforces itself, since it counts mentions without reading them.
A keyword rule's words are hidden by the admin's app before they get here:
each is a salted hash (`#` and 32 hex digits) that members' apps can match
a message against but not read. The server keeps them as they come.
"""

import json
import re

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import audit, events, permissions
from .i18n import _, ngettext
from .models import AutoModRule, db
from .validation import json_body, refuse

bp = Blueprint("automod", __name__, url_prefix="/api/v1")

KINDS = ("keyword", "links", "mentions")
MAX_WORDS = 1000


def rule_json(r: AutoModRule) -> dict:
    return {
        "id": r.id,
        "name": r.name,
        "kind": r.kind,
        "words": json.loads(r.words or "[]"),
        "salt": r.salt,
        "limit": r.limit,
        "exempt_role_ids": json.loads(r.exempt_role_ids or "[]"),
        "enabled": r.enabled,
    }


def rules_json() -> list[dict]:
    return [rule_json(r) for r in AutoModRule.query.order_by(AutoModRule.id)]


def _manager() -> None:
    if not permissions.can(current_user, None, "manage_server"):
        refuse(_("You need Manage Server to do that."), 403)


def _apply(rule: AutoModRule, data: dict) -> None:
    if "name" in data:
        rule.name = str(data.get("name") or "").strip()[:100] or _("Rule")
    if "words" in data:
        words = data["words"] if isinstance(data["words"], list) else []
        rule.words = json.dumps([w for w in (str(w).strip().lower()[:60] for w in words[:MAX_WORDS]) if w])
    if "salt" in data:
        salt = str(data.get("salt") or "")
        rule.salt = salt if re.fullmatch(r"[0-9a-f]{0,64}", salt) else ""
    if "limit" in data:
        limit = data["limit"]
        rule.limit = limit if type(limit) is int and 1 <= limit <= 50 else 5
    if "exempt_role_ids" in data:
        ids = data["exempt_role_ids"] if isinstance(data["exempt_role_ids"], list) else []
        rule.exempt_role_ids = json.dumps([i for i in ids if type(i) is int][:50])
    if "enabled" in data:
        rule.enabled = bool(data["enabled"])


def _saved(rule: AutoModRule, action: str):
    audit.record(action, "automod", rule.id, name=rule.name)
    db.session.commit()
    events.publish(None, {"type": "automod.changed"})
    return jsonify(rule=rule_json(rule))


@bp.get("/automod")
@login_required
def listing():
    return jsonify(rules=rules_json())


@bp.post("/automod")
@login_required
def create():
    """{name, kind, words, salt, limit, exempt_role_ids, enabled}."""
    _manager()
    data = json_body()
    if data.get("kind") not in KINDS:
        refuse(_("Choose keywords, links or mentions."))
    rule = AutoModRule(name="", kind=data["kind"], limit=5)
    _apply(rule, {"name": "", **data})
    db.session.add(rule)
    db.session.flush()
    return _saved(rule, "automod.create"), 201


@bp.patch("/automod/<int:rule_id>")
@login_required
def change(rule_id):
    _manager()
    rule = db.get_or_404(AutoModRule, rule_id)
    _apply(rule, json_body())
    return _saved(rule, "automod.update")


@bp.delete("/automod/<int:rule_id>")
@login_required
def remove(rule_id):
    _manager()
    rule = db.get_or_404(AutoModRule, rule_id)
    db.session.delete(rule)
    _saved(rule, "automod.delete")
    return jsonify(ok=True)


def check_mentions(data: dict) -> None:
    """The mention limit, for whoever no exempt role lets through."""
    named = data.get("mentions")
    count = len(named) if isinstance(named, list) else 0
    if not count:
        return
    mine = permissions.role_ids(current_user.id)
    for r in AutoModRule.query.filter_by(kind="mentions", enabled=True):
        if count > r.limit and not mine & set(json.loads(r.exempt_role_ids or "[]")):
            refuse(
                ngettext(
                    "Blocked by AutoMod: a message here may mention %(n)s person at most.",
                    "Blocked by AutoMod: a message here may mention %(n)s people at most.",
                    r.limit,
                )
                % {"n": r.limit},
                403,
            )
