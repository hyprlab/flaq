"""The public face of the server: the page at /.

Anyone can open it. It says which server this is and how to join it: get the
app and add this server by its address. Chat itself happens only in the apps;
the browser's other pages are the first-run setup and the admin console.
"""

from flask import Blueprint, current_app, render_template

from . import instance

bp = Blueprint("site", __name__)


@bp.get("/")
def index():
    download = current_app.config["SOURCE_URL"].rstrip("/") + "/releases?q=desktop"
    return render_template("site/index.html", server=instance.server_json(), download_url=download)
