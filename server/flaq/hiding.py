"""Hide my home address (docs/CONNECT.md#the-relay), on the admin console's
Flaq Connect page: the relay the gate sends everything through, and the
access key its operator gave out. With it on, the gate opens no router port,
offers no other way in, and lists the server nowhere while the relay is
down, so only the relay's operator learns the home's address.
"""

import re

from flask import Blueprint, jsonify

from .i18n import _
from .models import get_setting, set_setting
from .security import admin_required
from .validation import json_body, refuse

ADDR_RE = re.compile(r"^(?=.{1,253}:)[a-z0-9]([a-z0-9.-]*[a-z0-9])?:\d{1,5}$")

bp = Blueprint("hiding", __name__, url_prefix="/admin/connect/relay")


def setting() -> dict | None:
    """What the gate needs ({addr, key}), while it is on."""
    addr, key = get_setting("relay_addr") or "", get_setting("relay_key") or ""
    return {"addr": addr, "key": key} if get_setting("relay_on") == "1" and addr and key else None


def state_json() -> dict:
    key = get_setting("relay_key") or ""
    return {
        "on": setting() is not None,
        "addr": get_setting("relay_addr") or "",
        "key_hint": key[-4:] if key else "",
    }


@bp.post("")
@admin_required
def save():
    """{on, addr, key}: any of them; a key left out or empty keeps the saved one."""
    data = json_body()
    if "addr" in data:
        addr = str(data["addr"] or "").strip().lower().removeprefix("https://").rstrip("/")
        if addr and not ADDR_RE.match(addr):
            refuse(_("Give the relay's address as its host and port, such as relay.example.com:7443."))
        set_setting("relay_addr", addr)
    if data.get("key"):
        key = str(data["key"]).strip()
        if len(key) > 200:
            refuse(_("That access key is too long."))
        set_setting("relay_key", key)
    if "on" in data:
        if data["on"] and not (get_setting("relay_addr") and get_setting("relay_key")):
            refuse(_("Enter the relay's address and the access key its operator gave you first."))
        set_setting("relay_on", "1" if data["on"] else "0")
    return jsonify(relay=state_json())
