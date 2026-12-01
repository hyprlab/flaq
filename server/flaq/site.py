"""The public face of the server: the page at /, and a message link's page.

Anyone can open them. The page at / says which server this is and how to join
it: get the app and add this server by its address. A message link
(`/c/<conversation>/<message>`, copied in the app) opens the app on that
message, and says nothing of the message itself. Chat itself happens only in
the apps; the browser's other pages are the first-run setup and the admin
console.
"""

from flask import Blueprint, current_app, render_template, request

from . import instance
from .invites import app_link

bp = Blueprint("site", __name__)


@bp.get("/")
def index():
    download = current_app.config["SOURCE_URL"].rstrip("/") + "/releases?q=desktop"
    return render_template("site/index.html", server=instance.server_json(), download_url=download)


@bp.get("/c/<int:conv_id>/<int:msg_id>")
def message(conv_id, msg_id):
    """A message's link: open it in the app, where members can read it. The
    page is the same whether or not the message exists, so it tells no one."""
    del conv_id, msg_id
    return render_template(
        "site/message.html",
        server=instance.server_json(),
        app_link=app_link(request.base_url),
        download_url=current_app.config["APP_DOWNLOAD_URL"],
    )
