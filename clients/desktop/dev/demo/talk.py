"""Reads talk.txt, the demo community's conversations, into sections of
timed messages for seed.py. The format is described at the top of talk.txt."""

import random
import re
from dataclasses import dataclass, field
from datetime import datetime, timedelta
from pathlib import Path

HERE = Path(__file__).resolve().parent


@dataclass
class Message:
    who: str
    text: str
    at: datetime
    opts: dict = field(default_factory=dict)
    replies: list["Message"] = field(default_factory=list)


@dataclass
class Section:
    kind: str  # channel, dm or forum
    key: str  # a channel's key, or the other people of a DM, comma separated
    messages: list[Message] = field(default_factory=list)


def options(raw: str) -> dict:
    """`react 👍 a,b; pin; image 231` as {"react": [("👍", ["a", "b"])], "pin": "", "image": "231"}."""
    out: dict = {"react": []}
    for part in filter(None, (p.strip() for p in raw.split(";"))):
        name, _, value = part.partition(" ")
        if name == "react":
            emoji, _, who = value.partition(" ")
            out["react"].append((emoji, who.split(",")))
        else:
            out[name] = value.strip()
    return out


def lines_of(path: Path):
    """The file's lines without comments, a message's thread or forum
    replies joined to it up to its closing brace."""
    pending = ""
    for line in path.read_text().splitlines():
        if not pending and (not line.strip() or line.startswith("#")):
            continue
        pending = f"{pending}\n{line}" if pending else line
        if pending.count("{") <= pending.count("}"):
            yield pending
            pending = ""


class Clock:
    """The time each message goes at: set by @ lines, a few minutes on for each message."""

    def __init__(self, now: datetime, seed: int = 7):
        self.now, self.at, self.rand = now, now, random.Random(seed)

    def set(self, spec: str) -> None:
        spec = spec.strip()
        if spec.startswith("+"):
            self.at += timedelta(minutes=int(spec[1:]))
        elif spec.startswith("-"):
            self.at = self.now - timedelta(minutes=minutes(spec[1:]))
        else:
            days, hhmm = spec.split()
            hour, minute = map(int, hhmm.split(":"))
            day = self.now - timedelta(days=int(days))
            self.at = day.replace(hour=hour, minute=minute, second=self.rand.randint(0, 59))

    def next(self) -> datetime:
        at = self.at
        self.at += timedelta(
            minutes=self.rand.choice((1, 1, 2, 2, 3, 4, 6)), seconds=self.rand.randint(0, 50)
        )
        return min(at, self.now - timedelta(seconds=30))


def minutes(spec: str) -> int:
    return int(spec[:-1]) * (60 if spec.endswith("h") else 1)


def message(line: str, clock: Clock) -> Message:
    """One message, and its thread's replies when it starts one."""
    head, _, rest = line.partition("{")
    who, _, text = head.partition(":")
    body = rest.rsplit("}", 1)[0] if rest else ""
    opts_line, *reply_lines = body.split("\n")
    msg = Message(who.strip(), unescape(text.strip()), clock.next(), options(opts_line))
    for raw in reply_lines:
        reply_who, _, reply_text = raw.strip().removeprefix(">").partition(":")
        msg.replies.append(Message(reply_who.strip(), unescape(reply_text.strip()), clock.next()))
    return msg


def unescape(text: str) -> str:
    return text.replace("\\n", "\n")


def read(now: datetime, path: Path = HERE / "talk.txt") -> list[Section]:
    sections: list[Section] = []
    clock = Clock(now)
    for line in lines_of(path):
        if line.startswith("== "):
            kind, _, key = line[3:].partition(" ")
            sections.append(
                Section(kind, key) if key and kind in ("dm", "forum") else Section("channel", kind)
            )
        elif line.startswith("@ "):
            clock.set(line[2:])
        else:
            sections[-1].messages.append(message(line, clock))
    return sections


def mentions(text: str, users: dict[str, int], channels: dict[str, int]) -> str:
    """@handle and #channel as the mentions and links a message carries."""
    text = re.sub(r"@([a-z]+)", lambda m: f"<@{users[m[1]]}>" if m[1] in users else m[0], text)
    return re.sub(r"#([a-z-]+)", lambda m: f"<#{channels[m[1]]}>" if m[1] in channels else m[0], text)
