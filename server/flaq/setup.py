"""First-run setup wizard.

Shown exactly once: while the instance has zero users, every request is steered
to /setup. The wizard creates the admin account, the first channels (#general
and #random) and the initial instance settings in one POST, signs the admin
in to the admin console, and hands over to it. There is
no seeded account and no default password.
"""

from flask import Blueprint, Flask, current_app, jsonify, redirect, render_template, request, url_for
from flask_login import login_user
from sqlalchemy import text

from .i18n import N_, _
from .models import User, db, set_setting
from .passwords import clean_auth
from .validation import (
    bounded_int,
    check,
    clean_email,
    clean_name,
    email_problem,
    json_body,
    refuse,
)

bp = Blueprint("setup", __name__)

FIRST_ACCOUNT_LOCK = 0x61646D6E  # "admn"

NOT_SET_UP = N_(
    "This server is not set up yet. Its admin finishes setting it up in a browser, at its address."
)

# What a fresh install may still reach: the wizard, its files, the health check.
# The gate's own questions too: it starts with the server and waits to be listed.
OPEN_BEFORE_SETUP = (
    "setup.wizard",
    "setup.submit",
    "static",
    "health.healthz",
    "tokens.prelogin",
    "gate_api.state",
    "gate_api.device",
)


def init_app(app: Flask) -> None:
    # Once a user exists the answer can never go back to True, so it is kept
    # for the life of the app and the query skipped on every request.
    app.extensions["setup_done"] = False
    app.before_request(steer_to_setup)


def needs_setup() -> bool:
    if current_app.extensions["setup_done"]:
        return False
    if db.session.query(User.id).first() is not None:
        current_app.extensions["setup_done"] = True
        return False
    return True


def steer_to_setup():
    """A fresh install (zero users) goes to the wizard, nowhere else."""
    if request.endpoint in OPEN_BEFORE_SETUP:
        return None
    if needs_setup():
        if request.path.startswith("/api/") or request.path.startswith("/.well-known/"):
            return jsonify(error=_(NOT_SET_UP)), 503
        return redirect(url_for("setup.wizard"))
    return None


@bp.route("/setup")
def wizard():
    if not needs_setup():
        return redirect(url_for("auth.login"))
    return render_template(
        "setup.html",
        upload_mb=current_app.config["MAX_UPLOAD_MB"],
        worker=current_app.config["WORKER_MINUTES"],
    )


def refuse_if_done() -> None:
    if not needs_setup():
        refuse(_("This server is already set up."), 409)


def lock_first_account() -> None:
    """One request in any worker makes the first account: the others wait
    here until its transaction ends, then find the account."""
    db.session.rollback()  # look again, not at what an earlier check saw
    if db.engine.dialect.name == "postgresql":
        db.session.execute(text("SELECT pg_advisory_xact_lock(:k)"), {"k": FIRST_ACCOUNT_LOCK})
    else:
        # Any write takes SQLite's one write lock (database.py), even of no rows.
        db.session.execute(text("UPDATE users SET id = id WHERE 1 = 0"))


@bp.route("/setup", methods=["POST"])
def submit():
    refuse_if_done()
    data = json_body()
    username = clean_email(data.get("username"))
    check(email_problem(username))
    auth = clean_auth(data.get("auth"))  # derived from the password by the page
    worker = bounded_int(
        data.get("worker_minutes", current_app.config["WORKER_MINUTES"]),
        0,
        1440,
        N_("The background interval"),
        " minutes",
    )
    upload = data.get("max_upload_mb")
    if upload is not None:
        upload = bounded_int(upload, 1, 4096, N_("The largest upload"), " MB")

    # The check at the top is stale by now: other requests ran while this one
    # sent its body, which a client can delay for as long as it likes.
    lock_first_account()
    refuse_if_done()
    admin = User.create(username, auth, name=clean_name(data.get("name")), is_admin=True)
    login_user(admin, remember=True)
    first_channels()
    set_setting("registration_open", "1" if data.get("registration_open", True) else "0")
    set_setting("worker_minutes", str(worker))
    if upload is not None:
        set_setting("max_upload_mb", str(upload))

    current_app.extensions["setup_done"] = True
    return jsonify(ok=True, user_id=admin.id)


def first_channels() -> None:
    """#general, which everyone joins and can't leave, and #random."""
    from .channels import create_channel, join_default_channels

    create_channel("general", _("Announcements and conversation for everyone."), default=True)
    create_channel("random", _("Anything that does not fit elsewhere."), default=True)
    for user in User.query.all():
        join_default_channels(user)
