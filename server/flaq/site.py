"""The public face of the server: the landing page at /.

Anyone can open it. It says what this server is and offers the ways in: the
web app at /app, signing in, signing up when that is open, and, for an admin,
the console at /admin. Once desktop and phone apps exist, the web app becomes
the fallback and this page is where people find them.
"""

from flask import Blueprint, render_template

bp = Blueprint("site", __name__)


@bp.get("/")
def index():
    return render_template("site/index.html")
