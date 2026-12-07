"""The admin console at /admin: one server-rendered page per concern, for
admin accounts only, signed in at /admin/login (auth.py) or opened from an
app already signed in (/admin/enter). The JSON routes these pages call stay
in admin.py and turnstile.py, so apps and scripts can use them too.

    /admin            the overview: the numbers and how the server runs
    /admin/people     accounts: add, deactivate, reset a password, make admin
    /admin/settings   sign-up, the largest upload, background work, email
    /admin/security   Cloudflare Turnstile on the console's sign-in, and accounts from other homes
"""

from flask import Blueprint, abort, current_app, render_template, url_for

from . import admin, gifs, home, instance, mail, serverkey, turnstile, voice_channels
from . import connect as connect_settings
from .auth import registration_open
from .i18n import N_, _
from .models import db, int_setting
from .security import admin_required

bp = Blueprint("admin_pages", __name__, url_prefix="/admin")

#: The console's sections, in rail order: (view, label, icon). The
#: template draws the rail from this, so a new page is a row here, a view
#: below and its template in templates/admin/. Labels are translated in _page.
SECTIONS = (
    ("overview", N_("Overview"), "activity"),
    ("people", N_("People"), "people"),
    ("settings", N_("Server settings"), "sliders"),
    ("moderation", N_("Moderation"), "shield"),
    ("connect", N_("Flaq Connect"), "link"),
    ("security", N_("Security"), "security"),
)


def _page(section: str, **context):
    title = next(_(label) for name, label, _icon in SECTIONS if name == section)
    shown = [s for s in SECTIONS if s[0] != "connect" or connect_settings.offered()]
    nav = [(url_for(f"{bp.name}.{name}"), name, _(label), icon) for name, label, icon in shown]
    return render_template(f"admin/{section}.html", nav=nav, section=section, title=title, **context)


def _runtime() -> list[tuple[str, str]]:
    """How this server runs, as label and value rows for the overview."""
    redis = type(current_app.extensions["broker"]).__name__ == "RedisBroker"
    dialect = db.engine.dialect.name
    return [
        (_("Database"), {"postgresql": "PostgreSQL", "sqlite": "SQLite"}.get(dialect, dialect)),
        (_("Live updates"), _("Shared through Redis") if redis else _("Within one process")),
        (
            _("Sign-up"),
            _("Open: anyone with the address can create an account in the app")
            if registration_open()
            else _("Closed: people join by invite link, or admins add them"),
        ),
        # Translators: Turnstile is Cloudflare's product name; On and Off say whether it is in use.
        ("Turnstile", _("On") if turnstile.status()["on"] else _("Off")),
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
        inst_voice=voice_channels.max_bitrate(),
        **{f"inst_{k}": v for k, v in voice_channels.stream_limits().items()},
        server=instance.server_json(),
        mail=mail.settings_json(),
        gifs_on=gifs.on(),
    )


@bp.get("/moderation")
@admin_required
def moderation():
    from . import moderation as mod

    return _page("moderation", bans=mod.bans_shown(), entries=mod.audit_shown())


@bp.get("/connect")
@admin_required
def connect():
    if not connect_settings.offered():
        abort(404)
    return _page("connect", connect=connect_settings.state_json())


@bp.get("/security")
@admin_required
def security():
    homes = admin.homes_json() | {"domain": home.home_domain()}
    return _page("security", turnstile=turnstile.status(), homes=homes)
