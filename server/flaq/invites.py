"""Invite links (docs/API.md#invite-links): an admin makes them on the
People page, and anyone with one can make an account here, even while
sign-up is closed, until the link expires, is used up or is revoked.

The link opens /invite/<code>, a page that says how to join from the app,
and the app sends the code with the new account (tokens.py) or with a
passport from another home (joining.py). An invite only lets someone in: it
doesn't change which homes this server takes accounts from. Flaq Connect's
invite link (connect.py) is another thing, which leads apps to a server
without a domain."""

from datetime import timedelta

from flask import Blueprint, current_app, jsonify, render_template, request
from flask_login import current_user
from sqlalchemy import update

from . import instance
from .auth import THROTTLED, registration_open
from .formats import short_date
from .i18n import N_, _
from .models import Invite, db, utcnow
from .models.base import iso
from .security import admin_required
from .templating import server_address
from .validation import bounded_int, json_body, refuse

bp = Blueprint("invites", __name__)

CLOSED = N_("This server is not taking new accounts. Ask its admin for an invite link.")
# Why a link lets nobody in, by its state, and the status that says so.
REFUSALS = {
    "revoked": (N_("This invite link was revoked."), 410),
    "expired": (N_("This invite link has expired."), 410),
    "used_up": (N_("This invite link has been used up."), 410),
    "unknown": (N_("This invite link isn't valid."), 404),
}
LIFETIMES = (1, 7, 30, None)  # days; None: it never expires
MAX_LABEL = 60
MAX_USES = 10000
VANITY = "Vanity URL"  # the label of the server's own short invite


def problem(invite: Invite | None) -> tuple[str, int] | None:
    """Why this invite lets nobody in, worded for a person, and the status
    to answer with; None while it works."""
    state = invite.state() if invite is not None else "unknown"
    if state == "usable":
        return None
    message, status = REFUSALS[state]
    return _(message), status


def find(raw) -> Invite | None:
    """The invite a code names; the whole link pasted works too."""
    code = str(raw or "").strip().rstrip("/").rsplit("/invite/", 1)[-1]
    return Invite.query.filter_by(code=code).first() if code else None


def door(raw) -> Invite | None:
    """Whether someone new may make an account: with a usable invite, or
    while sign-up is open. Refuses with the reason otherwise, and gives
    back the invite, when one was sent, for count() to take a use of."""
    if not raw:
        if not registration_open():
            refuse(_(CLOSED), 403)
        return None
    invite = find(raw)
    refusal = problem(invite)
    if refusal:
        refuse(*refusal)
    return invite


def count(invite: Invite | None) -> None:
    """One use, taken only while the link still works, in one statement, so
    two people can't both have its last one. The caller's commit keeps it."""
    if invite is None:
        return
    taken = db.session.execute(
        update(Invite)
        .where(Invite.id == invite.id, Invite.usable_clause())
        .values(uses=Invite.uses + 1)
        .execution_options(synchronize_session=False)
    )
    if taken.rowcount != 1:
        db.session.refresh(invite)
        refuse(*(problem(invite) or (_(REFUSALS["used_up"][0]), 410)))


def link(invite: Invite) -> str:
    return f"{server_address()}/invite/{invite.code}"


def invite_json(invite: Invite) -> dict:
    return {
        "id": invite.id,
        "code": invite.code,
        "link": link(invite),
        "label": invite.label,
        "created_by": invite.created_by,
        "created_by_name": invite.maker.display_name if invite.maker else None,
        "created_at": iso(invite.created_at),
        "expires_at": iso(invite.expires_at),
        "max_uses": invite.max_uses,
        "uses": invite.uses,
        "state": invite.state(),
        "channel_id": invite.channel_id,
        "vanity": invite.label == VANITY,
    }


# ———— the admin console's People page ————


@bp.get("/admin/invites")
@admin_required
def listing():
    """Every link not revoked, newest first, those that ran out included."""
    rows = Invite.query.filter(Invite.revoked_at.is_(None)).order_by(Invite.id.desc())
    return jsonify(invites=[invite_json(i) for i in rows])


@bp.post("/admin/invites")
@admin_required
def create():
    """{label, days, max_uses}: days 1, 7 (when left out) or 30, or null
    for never; max_uses null or left out for no limit."""
    data = json_body()
    days = data.get("days", 7)
    if isinstance(days, bool) or days not in LIFETIMES:
        refuse(_("Choose when the link stops working."))
    uses = data.get("max_uses")
    invite = Invite(
        label=str(data.get("label") or "").strip()[:MAX_LABEL],
        created_by=current_user.id,
        expires_at=utcnow() + timedelta(days=days) if days else None,
        max_uses=None if uses in (None, "") else bounded_int(uses, 1, MAX_USES, N_("The number of uses")),
    )
    db.session.add(invite)
    db.session.commit()
    return jsonify(invite=invite_json(invite)), 201


@bp.post("/admin/invites/<int:invite_id>/revoke")
@admin_required
def revoke(invite_id):
    """{revoked}: true, or left out, stops the link at once; false brings
    it back, for Undo."""
    invite = db.get_or_404(Invite, invite_id)
    invite.revoked_at = utcnow() if json_body().get("revoked", True) else None
    db.session.commit()
    return jsonify(invite=invite_json(invite))


# ———— the link itself, for anyone ————


def _looked_up(code: str) -> Invite | None | bool:
    """The invite, or False when this address has asked for too many codes
    that match nothing: guessing them is slow as well as hopeless."""
    throttle = current_app.extensions["sign_in_throttle"]
    key = (request.remote_addr or "?", "invite")
    if throttle.too_many(key):
        return False
    invite = find(code)
    if invite is None:
        throttle.record(key)
    return invite


def _not_usable(message: str, status: int):
    message = f"{message} {_('Ask whoever sent it for a new one.')}" if status != 429 else message
    return render_template("error.html", code=status, title=_("Invite link"), message=message), status


@bp.get("/invite/<code>")
def page(code):
    """How to join with this link from the app."""
    invite = _looked_up(code)
    if invite is False:
        return _not_usable(_(THROTTLED), 429)
    refusal = problem(invite)
    if refusal:
        return _not_usable(*refusal)
    until = short_date(invite.expires_at, year=True) if invite.expires_at else None
    download = current_app.config["APP_DOWNLOAD_URL"]
    address = link(invite)
    return render_template(
        "site/invite.html",
        server=instance.server_json(),
        link=address,
        app_link=app_link(address),
        until=until,
        download_url=download,
    )


def app_link(address: str) -> str | None:
    """The link that opens the app on this invite: flaq:// and the address
    without its https:// (the desktop app's links.rs). None over plain
    HTTP, which the apps don't sign in over."""
    rest = address.removeprefix("https://")
    return None if rest == address else f"flaq://{rest}"


@bp.get("/api/v1/invites/<code>")
def lookup(code):
    """For an app given a link: which server it joins, and until when."""
    invite = _looked_up(code)
    if invite is False:
        refuse(_(THROTTLED), 429)
    refusal = problem(invite)
    if refusal:
        refuse(*refusal)
    return jsonify(name=instance.server_name(), expires_at=iso(invite.expires_at))
