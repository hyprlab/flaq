"""What every template can use: globals, the context processor, filters,
and the versioned URLs of the static files they link (static_url() for any
file, an import map for the JavaScript modules). Each page names its own
entry module (base.html's `entry`), and only that module's imports load."""

import os
import re
from datetime import datetime
from functools import lru_cache
from pathlib import Path

from flask import Flask, current_app, request, url_for

from . import auth, formats, i18n, icons, turnstile
from .i18n import _
from .models import utcnow
from .security import csrf_token


def _version(filename: str) -> int:
    try:
        return int(os.path.getmtime(os.path.join(current_app.static_folder, filename)))
    except OSError:
        return 0


def static_url(filename: str) -> str:
    """Static URL with an mtime cache-buster, so a redeploy invalidates
    browser caches at once."""
    return url_for("static", filename=filename, v=_version(filename))


# import ... from "./name.js" and import "./name.js", the only forms the modules use.
IMPORT_RE = re.compile(r"""^\s*import\s+(?:[^"';]+?\s+from\s+)?["']\./([\w-]+\.js)["']""", re.M)


@lru_cache(maxsize=16)
def _js_assets(folder: str, base: str, stamp: tuple, entry: str) -> tuple[dict, tuple[str, ...]]:
    """The import map, and the versioned URLs of the entry module and every
    module it imports. Cached until a file in static/js changes."""
    versioned = {name: f"{base}{name}?v={int(mtime)}" for name, mtime in stamp}
    graph, queue = [], [entry]
    while queue:
        name = queue.pop(0)
        path = Path(folder) / name
        # A missing module breaks the page's scripts, which check-code.py
        # reports; it must not break the page itself.
        if name not in graph and path.is_file():
            graph.append(name)
            queue += IMPORT_RE.findall(path.read_text(encoding="utf-8"))
    import_map = {"imports": {f"{base}{name}": url for name, url in versioned.items()}}
    return import_map, tuple(versioned[name] for name in graph)


def _js(entry: str) -> tuple[dict, tuple[str, ...]]:
    folder = os.path.join(current_app.static_folder, "js")
    # st_mtime, as static_url() reads it, so the versions agree.
    stamp = tuple(sorted((e.name, e.stat().st_mtime) for e in os.scandir(folder) if e.name.endswith(".js")))
    return _js_assets(folder, url_for("static", filename="js/"), stamp, entry)


def js_import_map(entry: str) -> dict:
    """Every module's plain URL mapped to its versioned one. A module imports
    another by a relative path, which has no version on it; the browser looks
    the resolved URL up here, so a redeploy is never served from a stale cache."""
    return _js(entry)[0]


def js_preloads(entry: str) -> tuple[str, ...]:
    """The entry module and everything it imports, for modulepreload: fetched
    at once, rather than discovered one import at a time."""
    return _js(entry)[1]


def server_address() -> str:
    """The address people add this server by in the app: PUBLIC_URL when set,
    otherwise the one this page was opened at."""
    return (current_app.config.get("PUBLIC_URL") or request.host_url).rstrip("/")


def ago(dt: datetime) -> str:
    seconds = int((utcnow() - dt).total_seconds())
    if seconds < 60:
        return _("now")
    minutes = seconds // 60
    if minutes < 60:
        # Translators: minutes ago, abbreviated: 5m ago.
        return _("%(n)sm ago") % {"n": minutes}
    hours = minutes // 60
    if hours < 24:
        # Translators: hours ago, abbreviated: 3h ago.
        return _("%(n)sh ago") % {"n": hours}
    days = hours // 24
    if days < 7:
        # Translators: days ago, abbreviated: 2d ago.
        return _("%(n)sd ago") % {"n": days}
    return formats.short_date(dt, year=days >= 365)


def init_app(app: Flask, version: str) -> None:
    i18n.init_app(app)

    # A variable, not app.config[...] inside _(), which the extractor would take for text.
    tagline = app.config["APP_TAGLINE"]

    @app.context_processor
    def inject_globals():
        return {
            "csrf_token": csrf_token,
            "turnstile_site_key": (turnstile.config() or {}).get("site_key", ""),
            "allow_registration": auth.registration_open(),
            "app_name": app.config["APP_NAME"],
            "app_tagline": _(tagline),
            "source_url": app.config["SOURCE_URL"],
            "app_version": version,
            # The package name, which is also the container name in compose.
            "app_package": app.import_name,
        }

    app.add_template_global(static_url)
    app.add_template_global(icons.icon)
    app.add_template_global(icons.sprite)
    app.add_template_global(js_preloads)
    app.add_template_global(js_import_map)
    app.add_template_global(server_address)
    app.add_template_filter(ago)
    app.add_template_filter(formats.number, "number")
