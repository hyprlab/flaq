"""Everything the admin console shows, as JSON, so an admin's app can show
it too (docs/API.md#administration): the server's numbers and how it runs,
and the current value of each setting the console changes."""

from flask import Blueprint, current_app, jsonify

from . import admin, gifs, home, mail, serverkey, turnstile
from .auth import registration_open
from .models import db, int_setting
from .security import admin_required
from .templating import server_address

bp = Blueprint("admin_state", __name__, url_prefix="/admin")


@bp.get("/state")
@admin_required
def state():
    from . import __version__

    keys = turnstile.status()
    return jsonify(
        version=__version__,
        address=server_address(),
        server_id=serverkey.server_id(),
        database=db.engine.dialect.name,
        shared_events=type(current_app.extensions["broker"]).__name__ == "RedisBroker",
        stats=admin.stats(),
        registration_open=registration_open(),
        worker_minutes=int_setting("worker_minutes", current_app.config["WORKER_MINUTES"]),
        max_upload_mb=int_setting("max_upload_mb", current_app.config["MAX_UPLOAD_MB"]),
        gifs=gifs.on(),
        mail=mail.settings_json(),
        turnstile={"on": keys["on"], "source": keys["source"], "site_key": keys["site_key"]},
        homes=admin.homes_json() | {"domain": home.home_domain()},
    )
