"""Checks on what a request sends, and refusing it in words.

A JSON route calls refuse() or check(); the handler errors.py registers turns
the refusal into {"error": "..."} with its status, which the client shows as
written. The sign-up form flashes the same texts instead, so
the checks return the text rather than raising.
"""

import re
from typing import NoReturn

from flask import request

from .i18n import N_, _, ngettext

EMAIL_RE = re.compile(r"^[^@\s]+@[^@\s]+\.[^@\s]+$")
MIN_PASSWORD = 8
MAX_EMAIL = 80  # users.username is VARCHAR(80)
MAX_NAME = 120  # users.name is VARCHAR(120)
EMAIL_TAKEN = N_("An account with that email already exists.")


class Refused(Exception):
    """A request turned down, with the reason written for a person."""

    def __init__(self, message: str, status: int = 400):
        super().__init__(message)
        self.message, self.status = message, status


def refuse(message: str, status: int = 400) -> NoReturn:
    raise Refused(message, status)


def check(problem: str | None, status: int = 400) -> None:
    """Refuse with the problem's text, if there is one."""
    if problem:
        refuse(problem, status)


def json_body() -> dict:
    """The request's JSON object, or an empty one for a body that isn't a
    JSON object (a list or a string would crash every ``.get``)."""
    data = request.get_json(silent=True)
    return data if isinstance(data, dict) else {}


def clean_email(raw) -> str:
    return (raw or "").strip().lower()


def clean_name(raw) -> str | None:
    return (raw or "").strip()[:MAX_NAME] or None


def email_problem(username: str) -> str | None:
    if len(username) > MAX_EMAIL or not EMAIL_RE.match(username):
        return _("Enter a valid email address.")
    return None


def password_problem(password: str) -> str | None:
    if len(password) < MIN_PASSWORD:
        return ngettext(
            "Passwords need at least %(n)s character.",
            "Passwords need at least %(n)s characters.",
            MIN_PASSWORD,
        ) % {"n": MIN_PASSWORD}
    return None


# The range a setting must fall in, by its unit ("", " minutes", " MB" or " kbps").
BETWEEN = {
    # Translators: %(setting)s is a setting's name, such as "The largest upload".
    "": N_("%(setting)s must be between %(low)s and %(high)s."),
    # Translators: %(setting)s is a setting's name, such as "The background interval".
    " minutes": N_("%(setting)s must be between %(low)s and %(high)s minutes."),
    # Translators: %(setting)s is a setting's name, such as "The largest upload".
    " MB": N_("%(setting)s must be between %(low)s and %(high)s MB."),
    # Translators: %(setting)s is a setting's name, such as "The bitrate".
    " kbps": N_("%(setting)s must be between %(low)s and %(high)s kbps."),
}


def bounded_int(value, low: int, high: int, label: str, unit: str = "") -> int:
    """An integer in [low, high], or a refusal naming the setting. The label
    is a marked constant (N_), translated here."""
    setting = _(label)
    try:
        number = int(value)
    except (TypeError, ValueError):
        # Translators: %(setting)s is a setting's name, such as "The largest upload".
        refuse(_("%(setting)s must be a number.") % {"setting": setting})
    if not low <= number <= high:
        refuse(_(BETWEEN[unit]) % {"setting": setting, "low": low, "high": high})
    return number
