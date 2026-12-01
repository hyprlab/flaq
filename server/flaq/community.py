"""Rules, screening, onboarding and the welcome, as Discord's community
settings (docs/API.md#community). An admin with Manage Server sets them;
every app reads them in the bootstrap.

With screening on, a member posts in channels only after accepting the
rules; with a verification wait, only once their account here is that many
minutes old. Onboarding asks new members a few questions whose answers give
them roles; the welcome describes the server and points to a few channels.
"""

import json
from datetime import timedelta

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import audit, people_status, permissions
from .i18n import _, ngettext
from .models import MemberRole, Role, User, db, get_setting, set_setting, utcnow
from .serialize import me_json
from .validation import bounded_int, json_body, refuse

bp = Blueprint("community", __name__, url_prefix="/api/v1")

KEY = "community"
MAX_RULES = 20
MAX_QUESTIONS = 5
MAX_OPTIONS = 10


def settings() -> dict:
    """Everything set, with defaults for what isn't."""
    try:
        saved = json.loads(get_setting(KEY) or "{}")
    except ValueError:
        saved = {}
    return {
        "rules": saved.get("rules", []),
        "screening": bool(saved.get("screening")),
        "verification_minutes": int(saved.get("verification_minutes") or 0),
        "welcome": saved.get("welcome", {"description": "", "channel_ids": []}),
        "onboarding": saved.get("onboarding", []),
    }


def _text(raw, most: int) -> str:
    return str(raw or "").strip()[:most]


def _ids(raw) -> list[int]:
    return [i for i in raw if type(i) is int][:MAX_OPTIONS] if isinstance(raw, list) else []


def _questions(raw) -> list[dict]:
    """[{title, options: [{label, role_ids}]}], cleaned."""
    if not isinstance(raw, list):
        return []
    roles = {r.id for r in Role.query.filter(Role.is_default.is_(False))}
    out = []
    for n, q in enumerate(raw[:MAX_QUESTIONS]):
        options = [
            {
                "id": m,
                "label": _text(o.get("label"), 60),
                "role_ids": [r for r in _ids(o.get("role_ids")) if r in roles],
            }
            for m, o in enumerate((q or {}).get("options", [])[:MAX_OPTIONS])
            if isinstance(o, dict) and _text(o.get("label"), 60)
        ]
        if _text((q or {}).get("title"), 100) and options:
            out.append({"id": n, "title": _text(q.get("title"), 100), "options": options})
    return out


@bp.get("/community")
@login_required
def read():
    return jsonify(settings())


@bp.put("/community")
@login_required
def change():
    """Any of {rules, screening, verification_minutes, welcome, onboarding}."""
    if not permissions.can(current_user, None, "manage_server"):
        refuse(_("You need Manage Server to do that."), 403)
    data, now = json_body(), settings()
    if "rules" in data:
        rules = data["rules"] if isinstance(data["rules"], list) else []
        now["rules"] = [t for t in (_text(r, 300) for r in rules[:MAX_RULES]) if t]
    if "screening" in data:
        now["screening"] = bool(data["screening"])
    if "verification_minutes" in data:
        now["verification_minutes"] = bounded_int(data["verification_minutes"], 0, 10080, "Verification")
    if isinstance(data.get("welcome"), dict):
        w = data["welcome"]
        now["welcome"] = {
            "description": _text(w.get("description"), 300),
            "channel_ids": _ids(w.get("channel_ids"))[:5],
        }
    if "onboarding" in data:
        now["onboarding"] = _questions(data["onboarding"])
    set_setting(KEY, json.dumps(now))
    audit.record("server.community")
    db.session.commit()
    from . import events

    events.publish(None, {"type": "community.changed"})
    return jsonify(now)


def check_screening(user: User) -> None:
    if permissions.can(user, None, "manage_server"):
        return
    now = settings()
    if now["screening"] and now["rules"] and user.rules_accepted_at is None:
        refuse(_("Read and accept the server's rules before you post."), 403)
    wait = now["verification_minutes"]
    if wait and user.created_at > utcnow() - timedelta(minutes=wait):
        left = max(1, int((user.created_at + timedelta(minutes=wait) - utcnow()).total_seconds() // 60) + 1)
        refuse(
            ngettext("You can post in %(n)s minute.", "You can post in %(n)s minutes.", left) % {"n": left},
            403,
        )


@bp.post("/me/rules")
@login_required
def accept_rules():
    user = current_user._get_current_object()
    user.rules_accepted_at = utcnow()
    db.session.commit()
    return jsonify(user=me_json(user))


@bp.post("/me/onboarding")
@login_required
def onboard():
    """{option_ids: ["question.option", ...]}: the roles those answers give."""
    chosen = json_body().get("option_ids")
    chosen = {str(c) for c in chosen} if isinstance(chosen, list) else set()
    user = current_user._get_current_object()
    have = permissions.role_ids(user.id)
    for q in settings()["onboarding"]:
        for o in q["options"]:
            if f"{q['id']}.{o['id']}" in chosen:
                for role_id in set(o["role_ids"]) - have:
                    db.session.add(MemberRole(user_id=user.id, role_id=role_id))
                    have.add(role_id)
    user.onboarded = True
    db.session.commit()
    permissions.forget()
    permissions.sync(user_ids=[user.id])
    people_status.publish_user(user)
    return jsonify(user=me_json(user))
