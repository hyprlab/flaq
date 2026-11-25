"""Message text: what it may hold, and the people and channels it names.

Mentions are stored as tokens, as Slack stores them, so a rename never
breaks an old message: ``<@7>`` a person, ``<#3>`` a channel, ``<!channel>``
and ``<!here>`` everyone in it. Clients that send plain ``@handle`` or
``#name`` get them converted here; the web client sends tokens already.
"""

import re

from .models import Conversation, User

MAX_TEXT = 40000
USER_TOKEN_RE = re.compile(r"<@(\d+)>")
CHANNEL_TOKEN_RE = re.compile(r"<#(\d+)>")
SPECIAL_RE = re.compile(r"<!(channel|here|everyone)>")
# A plain @handle or #name, not inside a word or an email address.
PLAIN_USER_RE = re.compile(r"(?<![\w<@.])@([a-z0-9][a-z0-9._-]{0,39})(?![\w-])", re.I)
PLAIN_CHANNEL_RE = re.compile(r"(?<![\w<&#])#([a-z0-9][a-z0-9_-]{0,79})(?![\w-])", re.I)
CODE_RE = re.compile(r"```.*?```|`[^`\n]*`", re.S)
SPECIALS = {"channel": "<!channel>", "everyone": "<!channel>", "here": "<!here>"}


def _outside_code(text: str, fn) -> str:
    """Apply fn to the text outside code spans and blocks, which stay literal."""
    out, last = [], 0
    for m in CODE_RE.finditer(text):
        out.append(fn(text[last : m.start()]))
        out.append(m.group(0))
        last = m.end()
    out.append(fn(text[last:]))
    return "".join(out)


def _users(part: str) -> str:
    def repl(m):
        word = m.group(1).lower().rstrip(".")
        if word in SPECIALS:
            return SPECIALS[word] + m.group(1)[len(word) :]
        user = User.query.filter_by(handle=word).first()
        return f"<@{user.id}>" + m.group(1)[len(word) :] if user else m.group(0)

    return PLAIN_USER_RE.sub(repl, part)


def _channels(part: str) -> str:
    def repl(m):
        conv = Conversation.query.filter_by(kind="channel", name=m.group(1).lower()).first()
        return f"<#{conv.id}>" if conv else m.group(0)

    return PLAIN_CHANNEL_RE.sub(repl, part)


def normalize(text: str) -> str:
    """Trimmed, with plain mentions turned into tokens."""
    text = (text or "").replace("\r\n", "\n").strip()
    return _outside_code(text, lambda part: _channels(_users(part)))


def mentioned_users(text: str) -> set[int]:
    return {int(i) for i in USER_TOKEN_RE.findall(CODE_RE.sub("", text))}


def specials(text: str) -> set[str]:
    """ "channel" and/or "here", when the text calls on everyone."""
    found = set(SPECIAL_RE.findall(CODE_RE.sub("", text)))
    return found - {"everyone"} | ({"channel"} if "everyone" in found else set())


def preview(text: str, names: dict[int, str] | None = None, limit: int = 140) -> str:
    """One line of plain text, for a notification or a search result."""
    names = names or {}
    plain = USER_TOKEN_RE.sub(lambda m: "@" + names.get(int(m.group(1)), "someone"), text)
    plain = CHANNEL_TOKEN_RE.sub("#channel", plain)
    plain = SPECIAL_RE.sub(lambda m: "@" + m.group(1), plain)
    plain = " ".join(plain.replace("```", "").replace("`", "").split())
    return plain if len(plain) <= limit else plain[: limit - 1] + "…"
