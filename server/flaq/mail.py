"""Email from this server: the SMTP server its admin sets on the console's
Server settings page, optional. With one set, people who forget their
password can ask the app for a link that sets a new one (forgot.py).

The settings live in the database and change without a restart. The
password is never shown again: the page says it is set, and a new one
replaces it. Mail goes out on a thread of its own, so a slow mail server
holds up nobody, and the answer to "send me a link" takes as long whether
or not the address has an account."""

import logging
import smtplib
import ssl
import threading
from dataclasses import dataclass
from email.message import EmailMessage
from email.utils import formatdate, make_msgid, parseaddr

from flask import Blueprint, jsonify
from flask_login import current_user

from .i18n import _
from .models import get_setting, set_setting
from .security import admin_required
from .templating import server_address
from .validation import json_body, refuse

bp = Blueprint("mail", __name__, url_prefix="/admin/mail")
log = logging.getLogger(__name__)

SECURITIES = ("starttls", "tls", "none")
TIMEOUT = 20


@dataclass
class Smtp:
    host: str
    port: int
    #: "starttls", "tls" or "none".
    security: str
    username: str
    password: str
    sender: str


class MailFailed(Exception):
    """What the mail server, or the way to it, said."""


def smtp() -> Smtp | None:
    """The mail server, once its address and sender are set."""
    host, sender = get_setting("smtp_host") or "", get_setting("smtp_from") or ""
    if not host or not sender:
        return None
    port = get_setting("smtp_port") or ""
    return Smtp(
        host=host,
        port=int(port) if port.isdigit() else 587,
        security=get_setting("smtp_security") or "starttls",
        username=get_setting("smtp_username") or "",
        password=get_setting("smtp_password") or "",
        sender=sender,
    )


def link_base() -> str:
    """Where emailed links point: the address the admin saved the mail
    server from. Never the address a request came in on, which whoever asks
    for a link could choose."""
    return get_setting("smtp_links") or ""


def offers_resets() -> bool:
    """Whether the apps offer "Forgot your password?" here (forgot.py)."""
    return smtp() is not None and bool(link_base())


def settings_json() -> dict:
    """The form's values; the password only as whether one is set."""
    keys = ("host", "port", "security", "username", "from")
    found = {key: get_setting(f"smtp_{key}") or "" for key in keys}
    return found | {"has_password": bool(get_setting("smtp_password")), "links": link_base()}


def _connect(server: Smtp) -> smtplib.SMTP:
    context = ssl.create_default_context()
    if server.security == "tls":
        return smtplib.SMTP_SSL(server.host, server.port, timeout=TIMEOUT, context=context)
    conn = smtplib.SMTP(server.host, server.port, timeout=TIMEOUT)
    if server.security != "none":
        conn.starttls(context=context)
    return conn


def _said(err: Exception) -> str:
    if isinstance(err, smtplib.SMTPResponseException):
        text = (
            err.smtp_error.decode(errors="replace")
            if isinstance(err.smtp_error, bytes)
            else str(err.smtp_error)
        )
        return f"{err.smtp_code} {text}".strip()
    return str(err) or type(err).__name__


def send(server: Smtp, to: str, subject: str, body: str) -> None:
    """Sends `body` to `to`; MailFailed with the mail server's own answer."""
    message = EmailMessage()
    message["From"], message["To"], message["Subject"] = server.sender, to, subject
    message["Date"], message["Message-ID"] = formatdate(localtime=False), make_msgid()
    message.set_content(body)
    try:
        with _connect(server) as conn:
            if server.username:
                conn.login(server.username, server.password)
            conn.send_message(message)
    except (smtplib.SMTPException, OSError, ValueError) as err:
        raise MailFailed(_said(err)) from err


def _deliver(server: Smtp, to: str, subject: str, body: str) -> None:
    try:
        send(server, to, subject, body)
    except MailFailed as err:
        log.warning("could not send mail: %s", err)


def later(server: Smtp, to: str, subject: str, body: str) -> threading.Thread:
    """Sends in the background: a message that can't go out doesn't stop
    what asked for it. The words are made before, in the asker's language."""
    thread = threading.Thread(target=_deliver, args=(server, to, subject, body), daemon=True)
    thread.start()
    return thread


def _sender_ok(sender: str) -> bool:
    name, address = parseaddr(sender)
    return "@" in address and " " not in address and bool(address.split("@")[-1])


@bp.post("")
@admin_required
def save():
    """{host, port, security, username, password, from}; a password left
    empty keeps the one saved. An empty host turns email off."""
    data = {key: str(value or "").strip() for key, value in json_body().items()}
    if data.get("port") and not (data["port"].isdigit() and 0 < int(data["port"]) < 65536):
        refuse(_("The port is a number, such as 587."))
    if data.get("security", "starttls") not in SECURITIES:
        refuse(_("Choose how to reach the mail server."))
    if data.get("from") and not _sender_ok(data["from"]):
        refuse(_("The sender is not an email address."))
    for key in ("host", "port", "security", "username", "from"):
        set_setting(f"smtp_{key}", data.get(key, ""))
    if data.get("password"):
        set_setting("smtp_password", data["password"])
    # Saved by an admin, so links point at an address someone chose on purpose.
    set_setting("smtp_links", server_address())
    return jsonify(ok=True, mail=settings_json())


@bp.post("/test")
@admin_required
def test():
    """A message to the admin asking, through the mail server as saved."""
    server = smtp()
    if server is None:
        refuse(_("Set a mail server and a sender first."))
    subject = _("A test message from Flaq")
    body = _(
        "This server can send email. People who forget their password can ask the app for a link to set a new one."
    )
    try:
        send(server, current_user.username, subject, body)
    except MailFailed as err:
        refuse(_("The mail server said: %(why)s") % {"why": str(err)}, 502)
    return jsonify(ok=True)
