"""Listing this server on Flaq Connect (docs/CONNECT.md), from the admin
console's Connect page: whether it is listed, on which Connects, who may
learn its address (invite links only, or anyone with its name), and the
invite secret, which Reset invite link and every deactivation replace.

The gate (gate/) does the listing; it reads these through gate_api.py and
writes how it is doing to gate-status.json in the data directory, shown on
the page. Nothing here is sent to a Connect by the server itself.
"""

import base64
import json
import re
import secrets
import time
from pathlib import Path

from flask import Blueprint, abort, current_app, jsonify

from . import hiding, serverkey
from .i18n import _, ngettext
from .models import get_setting, int_setting, set_setting
from .security import admin_required
from .validation import json_body, refuse

#: Flaq's own Connect, the one a new listing starts with.
DEFAULT_CONNECT = "connect.flaq.dev"
MOST_CONNECTS = 5
STATUS_FILE = "gate-status.json"
#: The gate rewrites its status every half minute; older means it stopped.
STATUS_STALE = 120
# The name rules, as crates/flaq-proto/src/names.rs has them (test_connect holds them together).
NAME_RE = re.compile(r"^(?!-)(?!.*--)[a-z0-9-]{3,32}(?<!-)$")
RESERVED = {
    "about", "abuse", "admin", "api", "app", "apps", "connect", "download", "flaq", "help", "invite", "join",
    "legal", "privacy", "relay", "security", "server", "servers", "settings", "static", "status", "support",
    "terms", "v1", "well-known", "www",
}  # fmt: skip
HOST_RE = re.compile(
    r"^(?=.{1,253}$)[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)*(:\d{1,5})?$"
)

bp = Blueprint("connect", __name__, url_prefix="/admin/connect")


def offered() -> bool:
    """Whether the console offers Flaq Connect, paused unless FLAQ_CONNECT=1."""
    return bool(current_app.config.get("FLAQ_CONNECT"))


@bp.before_request
def _paused():
    if not offered():
        abort(404)


def b64e(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def listed() -> bool:
    return get_setting("connect_on") == "1"


def hosts() -> list[str]:
    raw = get_setting("connect_hosts")
    return raw.split() if raw is not None else [DEFAULT_CONNECT]


def access() -> str:
    return "public" if get_setting("connect_access") == "public" else "invite"


def invite_secret() -> str:
    """32 random bytes, base64url: made the first time it is asked for."""
    secret = get_setting("invite_secret")
    if not secret:
        secret = b64e(secrets.token_bytes(32))
        set_setting("invite_secret", secret)
    return secret


def invite_epoch() -> int:
    return int_setting("invite_epoch", 1)


def reset_invite() -> None:
    """Every invite link given out so far stops working."""
    set_setting("invite_secret", b64e(secrets.token_bytes(32)))
    set_setting("invite_epoch", str(invite_epoch() + 1))


def name() -> str:
    return get_setting("connect_name") or ""


def contact() -> str:
    return get_setting("connect_contact") or ""


def claimed_on(host: str) -> bool:
    """Whether the gate says Connect `host` lists the server under its name."""
    status = gate_status() or {}
    found = next((c for c in status.get("connects", []) if c.get("host") == host), {})
    claim = found.get("name") or {}
    return bool(name()) and claim.get("name") == name() and bool(claim.get("ok"))


def invite_link() -> str:
    """By the server's name where the first Connect lists it under one, else by its id."""
    if not hosts():
        return ""
    host = hosts()[0]
    where = name() if claimed_on(host) else f"s/{serverkey.server_id()}"
    return f"https://{host}/{where}#k={invite_secret()}"


def gate_status() -> dict | None:
    """What the gate last said about itself, unless it is too old to trust."""
    path = Path(current_app.config["DATA_DIR"]) / STATUS_FILE
    try:
        if time.time() - path.stat().st_mtime > STATUS_STALE:
            return None
        return json.loads(path.read_text())
    except (OSError, ValueError):
        return None


def state_json() -> dict:
    return {
        "on": listed(),
        "hosts": hosts(),
        "access": access(),
        "invite_link": invite_link(),
        "id": serverkey.server_id(),
        "gate": gate_status(),
        "relay": hiding.state_json(),
        "name": name(),
        "contact": contact(),
    }


def _clean_hosts(value) -> list[str]:
    if not isinstance(value, list | str):
        refuse(_("List the Connects as host names."))
    found = value.split() if isinstance(value, str) else [str(h).strip() for h in value]
    found = list(dict.fromkeys(h.lower().removeprefix("https://").rstrip("/") for h in found if h))
    for host in found:
        if not HOST_RE.match(host):
            refuse(_("%(host)s is not a host name, such as connect.example.com.") % {"host": host})
    if len(found) > MOST_CONNECTS:
        refuse(
            ngettext(
                "List this server on at most %(n)s Connect.",
                "List this server on at most %(n)s Connects.",
                MOST_CONNECTS,
            )
            % {"n": MOST_CONNECTS}
        )
    return found


@bp.post("")
@admin_required
def save():
    """{on, hosts, access, name, contact}: any of them; each is saved as it passes."""
    data = json_body()
    if "hosts" in data:
        found = _clean_hosts(data["hosts"])
        if not found and (data.get("on") or (listed() and "on" not in data)):
            refuse(_("Name at least one Connect to list this server on."))
        set_setting("connect_hosts", " ".join(found))
    if "access" in data:
        if data["access"] not in ("invite", "public"):
            refuse(_("Choose invite links only or anyone with the name."))
        set_setting("connect_access", data["access"])
    if "name" in data:
        chosen = str(data["name"] or "").strip().lower()
        if chosen and (not NAME_RE.match(chosen) or chosen in RESERVED):
            refuse(
                _(
                    "A name has 3 to 32 lower-case letters, digits and single hyphens, and is not a word Connects keep."
                )
            )
        set_setting("connect_name", chosen)
    if "contact" in data:
        set_setting("connect_contact", str(data["contact"] or "").strip()[:200])
    if "on" in data:
        if data["on"] and not hosts():
            refuse(_("Name at least one Connect to list this server on."))
        set_setting("connect_on", "1" if data["on"] else "0")
    return jsonify(connect=state_json())


@bp.post("/invite/reset")
@admin_required
def reset():
    reset_invite()
    return jsonify(connect=state_json())
