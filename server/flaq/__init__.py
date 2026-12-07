"""Application factory.

create_app() assembles the app from modules that each do one thing: the
database connection (database), the session CSRF token and headers
(security), the first-run gate (setup), error pages (errors), what templates
see (templating), the sockets and their broker (realtime), migrations, and
the background worker. Blueprints hold the routes: the /api/v1 ones are the
apps' (docs/API.md); the rest are the public page, setup and the admin console.
"""

import logging

from flask import Flask

from . import (
    account,
    admin,
    admin_pages,
    admin_state,
    audit,
    auth,
    automod,
    bootstrap,
    bots,
    call_ring,
    call_state,
    calls,
    cli,
    commands,
    community,
    connect,
    conversations,
    emoji,
    errors,
    files,
    forgot,
    friends,
    gate_api,
    gifs,
    health,
    hiding,
    home,
    instance,
    invites,
    invites_app,
    joining,
    keys,
    layout,
    lists,
    mail,
    messages,
    migrations,
    moderation,
    owner,
    people,
    polls,
    previews,
    realtime,
    roles,
    rtc_proxy,
    scheduled,
    search,
    security,
    serverkey,
    setup,
    site,
    soundboard,
    stage,
    stickers,
    templating,
    threads,
    tokens,
    turnstile,
    voice_moderation,
    webhooks,
    worker,
)
from .config import Config
from .models import db

#: The single source of truth for the version. tools/bump-version.sh edits this
#: line; the admin console, /healthz, the release scripts and the Docker tags all
#: read it from here.
__version__ = "1.0.0-beta.12"

logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(name)s: %(message)s")

BLUEPRINTS = (
    site.bp,
    auth.bp,
    bootstrap.bp,
    setup.bp,
    account.bp,
    admin.bp,
    admin_pages.bp,
    admin_state.bp,
    owner.bp,
    turnstile.bp,
    health.bp,
    tokens.bp,
    forgot.bp,
    invites.bp,
    home.bp,
    joining.bp,
    conversations.bp,
    layout.bp,
    messages.bp,
    threads.bp,
    roles.bp,
    polls.bp,
    commands.bp,
    people.bp,
    files.bp,
    keys.bp,
    search.bp,
    lists.bp,
    emoji.bp,
    instance.bp,
    connect.bp,
    gate_api.bp,
    hiding.bp,
    mail.bp,
    gifs.bp,
    stickers.bp,
    friends.bp,
    bots.bp,
    webhooks.bp,
    previews.bp,
    audit.bp,
    automod.bp,
    community.bp,
    scheduled.bp,
    invites_app.bp,
    moderation.bp,
    calls.bp,
    call_state.bp,
    call_ring.bp,
    voice_moderation.bp,
    rtc_proxy.bp,
    stage.bp,
    soundboard.bp,
)


def _cooperative_postgres() -> None:
    """Under gunicorn's gevent workers, make psycopg2 yield while it waits
    on PostgreSQL, so one slow query doesn't stall every socket in the worker."""
    try:
        from gevent import monkey
    except ImportError:  # pragma: no cover
        return
    if monkey.is_module_patched("socket"):
        from psycogreen.gevent import patch_psycopg

        patch_psycopg()


def create_app(config_class=Config) -> Flask:
    app = Flask(__name__)
    app.config.from_object(config_class)

    if app.config["TRUST_PROXY"] > 0:
        from werkzeug.middleware.proxy_fix import ProxyFix

        hops = app.config["TRUST_PROXY"]
        app.wsgi_app = ProxyFix(app.wsgi_app, x_for=hops, x_proto=hops, x_host=hops)
    # Outermost: requests the gate forwards for the apps (docs/CONNECT.md).
    app.wsgi_app = gate_api.GateFor(app.wsgi_app, app.config["DATA_DIR"])
    serverkey.make(app.config["DATA_DIR"])

    _cooperative_postgres()
    db.init_app(app)
    auth.init_app(app)
    realtime.init_app(app)
    for blueprint in BLUEPRINTS:
        app.register_blueprint(blueprint)
    cli.register(app)

    # In this order: plain HTTP goes to the HTTPS address, then a fresh install
    # goes to the wizard before CSRF is checked.
    app.before_request(security.to_public_url)
    setup.init_app(app)
    security.init_app(app)
    errors.init_app(app)
    templating.init_app(app, __version__)

    with app.app_context(), migrations.schema_lock():
        db.create_all()
        migrations.migrate(app)

    worker.start(app)
    return app
