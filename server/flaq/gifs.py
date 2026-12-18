"""GIF search, as Discord's picker has it, through KLIPY (Tenor's API closed
in June 2026): off until an admin saves a KLIPY API key on the console's
Settings page.

The apps never reach KLIPY themselves: a search, and every picture the
picker shows, goes through this server, so KLIPY sees the server's address
and no one else's. What is searched for does reach the server and KLIPY in
plain text: it is not a message (docs/ENCRYPTION.md, "Visible to the
server"). The GIF chosen is then downloaded here by the app and sent sealed
like any picture, so readers fetch it from their own server.
"""

import hashlib
import re
from urllib.parse import quote, urlparse

import requests
from flask import Blueprint, Response, current_app, jsonify, request
from flask_login import login_required

from .i18n import _
from .models import get_setting, set_setting
from .security import admin_required
from .validation import json_body, refuse

bp = Blueprint("gifs", __name__)

KEY = "klipy_api_key"
KEY_RE = re.compile(r"^[A-Za-z0-9_-]{8,200}$")
PER_PAGE = 24
MOST_BYTES = 15 << 20
TIMEOUT = 8


def on() -> bool:
    return bool(get_setting(KEY))


def _customer() -> str:
    """The one id KLIPY knows this server by: the same for everyone here."""
    return hashlib.sha256(f"klipy|{current_app.config['SECRET_KEY']}".encode()).hexdigest()[:32]


def _klipy(key: str, q: str, page: int) -> dict:
    path = "search" if q else "trending"
    params = {"page": page, "per_page": PER_PAGE, "customer_id": _customer()}
    if q:
        params["q"] = q
    try:
        resp = requests.get(
            f"{current_app.config['KLIPY_API']}/{key}/gifs/{path}", params=params, timeout=TIMEOUT
        )
        if resp.status_code in (401, 403):
            refuse(_("KLIPY did not accept the API key."), 502)
        resp.raise_for_status()
        return resp.json().get("data") or {}
    except (requests.RequestException, ValueError, AttributeError):
        refuse(_("KLIPY did not answer. Try again in a moment."), 502)


def _media(sizes: dict, order: tuple[str, ...], kinds: tuple[str, ...]) -> dict | None:
    """The first of the sizes and kinds there is, its address made one of ours."""
    for size in order:
        for kind in kinds:
            found = ((sizes or {}).get(size) or {}).get(kind) or {}
            if found.get("url"):
                return {
                    "url": "/api/v1/gifs/media?u=" + quote(found["url"], safe=""),
                    "width": found.get("width") or 0,
                    "height": found.get("height") or 0,
                    "size": found.get("size") or 0,
                }
    return None


def gif_json(item: dict) -> dict | None:
    """One result, as the apps take it; None for an ad or one with no GIF."""
    if not isinstance(item, dict) or item.get("type") == "ad":
        return None
    sizes = item.get("file")
    gif = _media(sizes, ("md", "sm", "hd"), ("gif",))
    preview = _media(sizes, ("xs", "sm", "md"), ("webp", "gif"))
    if not gif or not preview:
        return None
    return {
        "id": str(item.get("slug") or ""),
        "title": str(item.get("title") or ""),
        "preview": preview,
        "gif": gif,
    }


@bp.get("/api/v1/gifs")
@login_required
def search():
    """?q= words (none: trending) and ?page= from 1 → {gifs, more}."""
    key = get_setting(KEY)
    if not key:
        refuse(_("GIF search is off on this server."), 404)
    q = request.args.get("q", "").strip()[:100]
    page = max(1, min(50, request.args.get("page", 1, type=int)))
    data = _klipy(key, q, page)
    found = [g for g in map(gif_json, data.get("data") or []) if g]
    return jsonify(gifs=found, more=bool(data.get("has_next")))


def klipy_address(raw: str) -> str | None:
    """`raw` when it is a picture of KLIPY's (or of KLIPY_API's stand-in)."""
    url, api = urlparse(raw), urlparse(current_app.config["KLIPY_API"])
    host = url.hostname or ""
    if url.scheme == "https" and (host == "klipy.com" or host.endswith(".klipy.com")):
        return raw
    if (url.scheme, url.netloc) == (api.scheme, api.netloc) and api.hostname != "api.klipy.com":
        return raw
    return None


@bp.get("/api/v1/gifs/media")
@login_required
def media():
    """A picture from KLIPY, fetched here: ?u= its address, KLIPY's only."""
    address = klipy_address(request.args.get("u", ""))
    if not on() or address is None:
        refuse(_("That picture is not one of KLIPY's."), 404)
    try:
        # Not followed: a redirect could lead away from KLIPY.
        resp = requests.get(address, timeout=TIMEOUT, stream=True, allow_redirects=False)
        if resp.status_code != 200:
            raise requests.HTTPError(str(resp.status_code))
        body = resp.raw.read(MOST_BYTES + 1, decode_content=True)
    except requests.RequestException:
        refuse(_("KLIPY did not answer. Try again in a moment."), 502)
    if len(body) > MOST_BYTES:
        refuse(_("That GIF is too large."), 413)
    kind = resp.headers.get("Content-Type", "")
    kind = kind if kind.startswith("image/") else "application/octet-stream"
    return Response(body, mimetype=kind, headers={"Cache-Control": "private, max-age=86400"})


@bp.post("/admin/gifs")
@admin_required
def save_key():
    """{key}: a KLIPY API key, tried before it is kept; empty turns GIFs off."""
    key = str(json_body().get("key") or "").strip()
    if key and not KEY_RE.match(key):
        refuse(_("That doesn't look like a KLIPY API key."))
    if key:
        _klipy(key, "", 1)
    set_setting(KEY, key)
    return jsonify(ok=True, on=bool(key))
