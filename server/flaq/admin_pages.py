"""The admin console at /admin: one server-rendered page per concern, for
admin accounts only, signed in at /admin/login (auth.py) or opened from an
app already signed in (/admin/enter). The JSON routes these pages call stay
in admin.py and turnstile.py, so apps and scripts can use them too.

    /admin            the overview: the numbers and how the server runs
    /admin/people     accounts: add, deactivate, reset a password, make admin
    /admin/settings   sign-up, the largest upload, background work
    /admin/security   Cloudflare Turnstile on the console's sign-in
"""

from flask import Blueprint, current_app, render_template, url_for

from . import admin, instance, serverkey, turnstile
from . import connect as connect_settings
from .auth import registration_open
from .models import db, int_setting
from .security import admin_required

bp = Blueprint("admin_pages", __name__, url_prefix="/admin")

#: The console's sections, in rail order: (view, label, icon). The
#: template draws the rail from this, so a new page is a row here, a view
#: below and its template in templates/admin/.
SECTIONS = (
    ("overview", "Overview", "activity"),
    ("people", "People", "people"),
    ("settings", "Server settings", "sliders"),
    ("connect", "Flaq Connect", "link"),
    ("security", "Security", "security"),
)


def _page(section: str, **context):
    title = next(label for name, label, _ in SECTIONS if name == section)
    nav = [(url_for(f"{bp.name}.{name}"), name, label, icon) for name, label, icon in SECTIONS]
    return render_template(f"admin/{section}.html", nav=nav, section=section, title=title, **context)


def _runtime() -> list[tuple[str, str]]:
    """How this server runs, as label and value rows for the overview."""
    redis = type(current_app.extensions["broker"]).__name__ == "RedisBroker"
    dialect = db.engine.dialect.name
    return [
        ("Database", {"postgresql": "PostgreSQL", "sqlite": "SQLite"}.get(dialect, dialect)),
        ("Live updates", "Shared through Redis" if redis else "Within one process"),
        (
            "Sign-up",
            "Open: anyone with the address can create an account in the app"
            if registration_open()
            else "Closed; admins add people",
        ),
        ("Turnstile", "On" if turnstile.status()["on"] else "Off"),
    ]


@bp.get("")
@admin_required
def overview():
    return _page("overview", stats=admin.stats(), runtime=_runtime(), server_id=serverkey.server_id())


@bp.get("/people")
@admin_required
def people():
    return _page("people")


@bp.get("/settings")
@admin_required
def settings():
    return _page(
        "settings",
        inst_worker=int_setting("worker_minutes", current_app.config["WORKER_MINUTES"]),
        inst_upload=int_setting("max_upload_mb", current_app.config["MAX_UPLOAD_MB"]),
        server=instance.server_json(),
    )


@bp.get("/connect")
@admin_required
def connect():
    return _page("connect", connect=connect_settings.state_json())


@bp.get("/security")
@admin_required
def security():
    return _page("security", turnstile=turnstile.status())
