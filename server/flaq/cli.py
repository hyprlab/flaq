"""Command-line tools for running an instance.

Inside the container:

    docker exec -it flaq flask create-user you@example.com --admin
    docker exec -it flaq flask reset-password you@example.com
    docker exec flaq flask backup /data/backup-$(date +%F).db   (SQLite; pg_dump for PostgreSQL)
    docker exec flaq flask turnstile off

(The image sets FLASK_APP, so no --app is needed inside the container.)

``reset-password`` is the way back in for an admin locked out of the only admin
account, when the server has no mail server set to email a link (forgot.py).
``turnstile off`` is the way back in when a Turnstile widget stops working
(its hostname list changed, Cloudflare is unreachable) and nobody can sign in.
"""

import sqlite3
from pathlib import Path

import click
from flask import Flask, current_app
from flask.cli import with_appcontext

from . import turnstile as turnstile_feature
from .models import User, db, set_setting
from .passwords import auth_secret
from .validation import EMAIL_RE, password_problem


def register(app: Flask) -> None:
    app.cli.add_command(create_user)
    app.cli.add_command(reset_password)
    app.cli.add_command(backup)
    app.cli.add_command(turnstile)


def _ask_password() -> str:
    password = click.prompt("Password", hide_input=True, confirmation_prompt=True)
    problem = password_problem(password)
    if problem:
        raise click.ClickException(problem)
    return password


@click.command("create-user")
@with_appcontext
@click.argument("username")
@click.option("--name", default=None, help="Display name.")
@click.option("--admin", is_flag=True, help="Make the account an admin.")
def create_user(username, name, admin):
    """Create an account."""
    username = username.strip().lower()
    # Unlike sign-up, no length limit, and the name is kept as given.
    if not EMAIL_RE.match(username):
        raise click.ClickException("The username must be an email address.")
    if User.find(username):
        raise click.ClickException(f"{username} already exists.")
    User.create_with_password(username, _ask_password(), name=name, is_admin=admin)
    click.echo(f"Created {username}{' (admin)' if admin else ''}.")


@click.command("reset-password")
@with_appcontext
@click.argument("username")
def reset_password(username):
    """Set a new password for an account. Its messages stay readable once a
    another member's app shares the keys again with the new identity."""
    user = User.find(username)
    if not user:
        raise click.ClickException(f"No account called {username}.")
    user.set_password(auth_secret(_ask_password(), user.kdf_salt, user.kdf_iterations))
    user.forget_identity()
    db.session.commit()
    click.echo(
        f"Password updated for {user.username}. When they sign in with it, their messages unlock "
        "again as soon as another member's app is online."
    )


@click.command("backup")
@with_appcontext
@click.argument("destination", type=click.Path(dir_okay=False, path_type=Path))
def backup(destination: Path):
    """Write a consistent copy of the SQLite database, safe while the app runs.

    Uses SQLite's online backup API, so a write in progress can't leave a torn
    copy the way copying the file (and its -wal) by hand can. A PostgreSQL
    database is backed up with pg_dump instead.
    """
    uri = current_app.config["SQLALCHEMY_DATABASE_URI"]
    if uri.startswith("postgres"):
        raise click.ClickException(
            "This server keeps its data in PostgreSQL, which this command can't copy. "
            'Use pg_dump instead, for example: pg_dump "$DATABASE_URL" > flaq.sql'
        )
    if not uri.startswith("sqlite:///"):
        raise click.ClickException("backup only knows how to copy a SQLite database.")
    source = uri.removeprefix("sqlite:///")
    if destination.exists():
        raise click.ClickException(f"{destination} already exists.")
    src = sqlite3.connect(source)
    dst = sqlite3.connect(destination)
    try:
        src.backup(dst)
    finally:
        dst.close()
        src.close()
    click.echo(f"Backed up to {destination} ({destination.stat().st_size // 1024} KB).")
    click.echo(
        "Messages in it are end-to-end encrypted, so only the apps of the people in each conversation can read them. "
        f"Uploaded files are not in it; they are in {current_app.config['FILES_DIR']}."
    )


@click.group("turnstile")
def turnstile():
    """Cloudflare Turnstile on the admin console's sign-in page."""


@turnstile.command("status")
@with_appcontext
def turnstile_status():
    """Say whether Turnstile is on, and where its keys come from."""
    keys = turnstile_feature.config()
    if keys is None:
        click.echo("Turnstile is off.")
    else:
        click.echo(f"Turnstile is on, site key {keys['site_key']}, from the {keys['source']}.")


@turnstile.command("off")
@with_appcontext
def turnstile_off():
    """Turn Turnstile off. The saved keys are kept; Settings > Security turns it
    back on after a successful challenge."""
    set_setting("turnstile_enabled", "0")
    click.echo("Turnstile is off. The admin console's sign-in no longer shows a challenge.")
