"""Kicking, banning and timing out, as Discord has them (docs/API.md#moderation).

A kick deactivates the account and signs it out; an invite lets the person
back in, as a new invite would on Discord. A ban does the same and keeps an
invite from letting them back, until unbanned, and may delete what they said
in the last hour, day or week. A timeout lets someone read but not post,
react or start threads until it ends. Each needs its permission and a top
role above the other person's, and goes in the audit log.
"""

from datetime import timedelta

from flask import Blueprint, jsonify
from flask_login import current_user, login_required

from . import audit, epochs, events, people_status, permissions
from .i18n import N_, _
from .models import ApiToken, Ban, Conversation, MemberRole, Membership, Message, User, db, utcnow
from .models.base import iso
from .validation import json_body, refuse

bp = Blueprint("moderation", __name__, url_prefix="/api/v1")

MAX_REASON = 512
TIMEOUT_MINUTES = (1, 5, 10, 60, 1440, 10080)  # 60 seconds to a week
DELETE_HOURS = (0, 1, 24, 168)


def _may(name: str, problem: str) -> None:
    if not permissions.can(current_user, None, name):
        refuse(problem, 403)


def _target(user_id: int) -> User:
    """Someone the caller may act on: not themselves, and below them."""
    from .roles import top_position

    user = db.session.get(User, user_id)
    if user is None:
        refuse(_("That person is not on this server."), 404)
    if user.id == current_user.id:
        refuse(_("You can't do that to yourself."))
    if user.is_admin or top_position(user) >= top_position(current_user):
        refuse(_("Their highest role is as high as yours, or higher."), 403)
    return user


def _reason() -> str:
    return str(json_body().get("reason") or "").strip()[:MAX_REASON]


def remove(user: User) -> None:
    """Deactivated: signed out everywhere, now; what follows sealed under keys
    their devices don't hold. The caller commits first."""
    ApiToken.query.filter_by(user_id=user.id).delete()
    db.session.commit()
    people_status.publish_user(user)
    events.to_user(user.id, {"type": "session.ended"})
    epochs.needs_rotation(
        cid for (cid,) in db.session.query(Membership.conversation_id).filter_by(user_id=user.id)
    )


def readmit(user: User, invite) -> bool:
    """A kicked person back through a working invite; never a banned one."""
    from . import invites

    if user.is_active or user.kicked_at is None or db.session.get(Ban, user.id) is not None:
        return False
    door = invites.find(invite)
    if door is None or invites.problem(door) is not None:
        return False
    invites.count(door)
    user.is_active, user.kicked_at = True, None
    db.session.commit()
    return True


@bp.post("/users/<int:user_id>/kick")
@login_required
def kick(user_id):
    """{reason}."""
    _may("kick_members", _("You need Kick Members to do that."))
    user = _target(user_id)
    user.is_active, user.kicked_at = False, utcnow()
    audit.record("member.kick", "user", user.id, reason=_reason())
    remove(user)
    return jsonify(ok=True)


def _forget_recent(user: User, hours: int) -> None:
    from .messaging import delete

    if not hours:
        return
    since = utcnow() - timedelta(hours=hours)
    recent = Message.query.filter(
        Message.user_id == user.id, Message.created_at >= since, Message.deleted_at.is_(None)
    )
    for msg in recent.all():
        delete(msg, db.session.get(Conversation, msg.conversation_id), force=True)


@bp.post("/users/<int:user_id>/ban")
@login_required
def ban(user_id):
    """{reason, delete_hours}: 0, 1, 24 or 168 hours of their messages go."""
    _may("ban_members", _("You need Ban Members to do that."))
    user = _target(user_id)
    hours = json_body().get("delete_hours", 0)
    if hours not in DELETE_HOURS:
        refuse(_("Choose how much of what they said to delete."))
    reason = _reason()
    db.session.merge(Ban(user_id=user.id, reason=reason, by_id=current_user.id))
    user.is_active, user.kicked_at = False, None
    audit.record("member.ban", "user", user.id, reason=reason, delete_hours=hours or None)
    remove(user)
    _forget_recent(user, hours)
    return jsonify(ok=True)


@bp.get("/bans")
@login_required
def bans():
    _may("ban_members", _("You need Ban Members to do that."))
    rows = Ban.query.order_by(Ban.created_at.desc())
    return jsonify(
        bans=[
            {"user_id": b.user_id, "reason": b.reason, "by": b.by_id, "at": iso(b.created_at)} for b in rows
        ]
    )


@bp.delete("/bans/<int:user_id>")
@login_required
def unban(user_id):
    """The ban lifted; the person can come back with an invite, like a kick."""
    _may("ban_members", _("You need Ban Members to do that."))
    row = db.session.get(Ban, user_id)
    if row is not None:
        db.session.delete(row)
        user = db.session.get(User, user_id)
        if user is not None and not user.is_active:
            user.kicked_at = utcnow()
        audit.record("member.unban", "user", user_id)
        db.session.commit()
    return jsonify(ok=True)


@bp.put("/users/<int:user_id>/nickname")
@login_required
def nickname(user_id):
    """{nickname}: shown in place of their name; empty clears it. Your own
    with Change Nickname, anyone below you with Manage Nicknames."""
    if user_id == current_user.id:
        _may("change_nickname", _("You need Change Nickname to do that."))
        user = current_user._get_current_object()
    else:
        _may("manage_nicknames", _("You need Manage Nicknames to do that."))
        user = _target(user_id)
    user.nickname = str(json_body().get("nickname") or "").strip()[:32]
    audit.record("member.nickname", "user", user.id, name=user.nickname)
    db.session.commit()
    people_status.publish_user(user)
    return jsonify(ok=True)


@bp.put("/users/<int:user_id>/timeout")
@login_required
def timeout(user_id):
    """{minutes, reason}: 1, 5, 10, 60, 1440 or 10080; null ends it."""
    _may("moderate_members", _("You need Timeout Members to do that."))
    user = _target(user_id)
    minutes = json_body().get("minutes")
    if minutes is not None and minutes not in TIMEOUT_MINUTES:
        refuse(_("Choose how long the timeout lasts."))
    user.timeout_until = utcnow() + timedelta(minutes=minutes) if minutes else None
    audit.record("member.timeout", "user", user.id, minutes=minutes, reason=_reason())
    db.session.commit()
    people_status.publish_user(user)
    return jsonify(ok=True, timeout_until=iso(user.timeout_until))


def timed_out(user: User) -> bool:
    return user.timeout_until is not None and user.timeout_until > utcnow()


def check_not_timed_out() -> None:
    if timed_out(current_user):
        refuse(_("You're timed out until %(time)s.") % {"time": iso(current_user.timeout_until)}, 403)


@bp.post("/members/prune")
@login_required
def prune():
    """{days, dry_run}: kicks everyone with no role and no message in that
    many days (7 or 30); a dry run only counts them."""
    _may("kick_members", _("You need Kick Members to do that."))
    data = json_body()
    days = data.get("days")
    if days not in (7, 30):
        refuse(_("Choose 7 or 30 days."))
    since = utcnow() - timedelta(days=days)
    spoke = {uid for (uid,) in db.session.query(Message.user_id).filter(Message.created_at >= since)}
    held = {uid for (uid,) in db.session.query(MemberRole.user_id)}
    quiet = [
        u
        for u in User.query.filter(
            User.is_active.is_(True), User.is_admin.is_(False), User.created_at < since
        )
        if u.id not in spoke and u.id not in held and u.id != current_user.id
    ]
    if not data.get("dry_run"):
        for user in quiet:
            user.is_active, user.kicked_at = False, utcnow()
        audit.record("member.prune", days=days, removed=len(quiet))
        db.session.commit()
        for user in quiet:
            remove(user)
    return jsonify(count=len(quiet))


# ———— the admin console's Moderation page (admin_pages.py) ————

# What each audit entry's action reads as, after who did it.
ACTIONS = {
    "member.kick": N_("kicked"),
    "member.ban": N_("banned"),
    "member.unban": N_("unbanned"),
    "member.timeout": N_("timed out"),
    "member.prune": N_("pruned members"),
    "member.roles": N_("changed the roles of"),
    "role.create": N_("created the role"),
    "role.update": N_("changed the role"),
    "role.delete": N_("deleted the role"),
    "channel.rename": N_("renamed a channel to"),
    "channel.slowmode": N_("set slowmode in a channel"),
    "emoji.create": N_("added an emoji"),
    "emoji.delete": N_("removed an emoji"),
    "invite.create": N_("made an invite"),
    "invite.revoke": N_("revoked an invite"),
    "invite.vanity": N_("set the vanity code"),
    "bot.create": N_("made the bot"),
    "bot.delete": N_("removed the bot"),
    "webhook.create": N_("made the webhook"),
    "webhook.delete": N_("deleted the webhook"),
    "event.create": N_("created the event"),
    "server.community": N_("changed the community settings"),
    "server.owner": N_("handed the server to"),
}


def _names(ids) -> dict[int, str]:
    rows = User.query.filter(User.id.in_({i for i in ids if i})).all() if ids else []
    return {u.id: u.display_name for u in rows}


def bans_shown() -> list[dict]:
    from .formats import short_date

    rows = Ban.query.order_by(Ban.created_at.desc()).all()
    names = _names([b.user_id for b in rows])
    return [
        {
            "user_id": b.user_id,
            "name": names.get(b.user_id, "?"),
            "reason": b.reason,
            "when": short_date(b.created_at),
        }
        for b in rows
    ]


def audit_shown(limit: int = 100) -> list[dict]:
    import json

    from .formats import short_date
    from .models import AuditEntry

    rows = AuditEntry.query.order_by(AuditEntry.id.desc()).limit(limit).all()
    names = _names([e.user_id for e in rows] + [e.target_id for e in rows if e.target_type == "user"])
    shown = []
    for e in rows:
        details = json.loads(e.details or "{}")
        target = names.get(e.target_id, "") if e.target_type == "user" else details.get("name", "")
        actor = names.get(e.user_id) or _("Someone")
        shown.append(
            {
                "actor": actor,
                "action": e.action,
                "target": target,
                "reason": details.get("reason"),
                "when": short_date(e.created_at),
            }
        )
    return shown
