"""The made-up members of the demo Hyprlab community (seed.py), from
people.txt: each as (handle, name, face, roles, extras), face the number of a
generated picture in the faces folder (face07.jpg) or None for initials,
roles keys of ROLES, extras the profile (pronouns, bio, status, accent)."""

from pathlib import Path

PASSWORD = "flaq-demo-2026"
DOMAIN = "example.com"
VIEWER = "elena"  # the account the screenshots are taken as: the owner

# key: (name, color, hoisted), highest first.
ROLES = {
    "team": ("Team", 0x7C5CFF, True),
    "mod": ("Moderators", 0x14B8A6, True),
    "contrib": ("Contributors", 0xF59E0B, False),
    "beta": ("Beta Testers", 0x22C55E, False),
    "supporter": ("Supporters", 0xEC4899, False),
}

# Shown as connected while life.py runs, and how: the rest are offline.
ONLINE = {
    "daniel": "online", "priya": "online", "lukas": "dnd", "mei": "online", "sofia": "online",
    "jordan": "idle", "felix": "online", "kai": "dnd", "tom": "online", "amara": "online",
    "nico": "idle", "marco": "online", "chloe": "online", "leo": "online", "tala": "idle",
    "noor": "online", "malik": "online", "ingrid": "online",
}  # fmt: skip

# The viewer's friends, friendships among the rest (for mutual friends on
# profiles), and requests waiting for the viewer to answer.
FRIENDS = ["daniel", "priya", "lukas", "mei", "sofia", "jordan", "claire", "tom", "chloe", "kai", "felix",
           "marco", "amara", "nico", "tala"]  # fmt: skip
PAIRS = [("daniel", "priya"), ("daniel", "lukas"), ("priya", "lukas"), ("mei", "priya"), ("sofia", "jordan"),
         ("sofia", "claire"), ("kai", "malik"), ("kai", "leo"), ("chloe", "ruth"), ("tom", "marco")]  # fmt: skip
REQUESTS = ["noor", "dev"]

# How long ago the first members joined, in days; the rest over the last year.
JOINED_DAYS = {"elena": 400, "daniel": 398, "priya": 390, "lukas": 380, "mei": 360}


def member(line: str) -> tuple:
    parts = [part.strip() for part in line.split("|")] + [""] * 9
    handle, name, face, roles, pronouns, bio, emoji, text, accent = parts[:9]
    extras: dict = {k: v for k, v in (("pronouns", pronouns), ("bio", bio)) if v}
    if emoji:
        extras["status"] = (emoji, text)
    if accent:
        extras["accent"] = int(accent.lstrip("#"), 16)
    return handle, name, None if face == "-" else int(face), [r for r in roles.split(",") if r], extras


MEMBERS = [
    member(line)
    for line in (Path(__file__).resolve().parent / "people.txt").read_text().splitlines()
    if line.strip() and not line.startswith("#")
]
