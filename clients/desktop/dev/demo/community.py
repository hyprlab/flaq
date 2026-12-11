"""The demo Hyprlab community's shape (seed.py): the server's name and
picture, everyone's account and profile, roles, custom emoji, categories and
channels. Every account signs in as an app does, with keys of its own."""

import io
import re
from dataclasses import dataclass, field
from pathlib import Path

import requests
from flaqclient import Person, RequestsTransport
from people import DOMAIN, FRIENDS, MEMBERS, PAIRS, PASSWORD, REQUESTS, ROLES, VIEWER

CSRF_RE = re.compile(r'name="csrf" content="([^"]+)"')

# (category, [(key, name, type, topic)]). #general and #random come with the
# server; random becomes off-topic. Private channels are only the Team's.
CHANNELS = [
    (
        "Information",
        [
            ("welcome", "welcome", "text", "Start here"),
            ("announcements", "announcements", "announcement", "Releases and news from the Hyprlab team"),
        ],
    ),
    (
        "Community",
        [
            ("general", "general", "text", "Anything Hyprlab, or anything at all"),
            ("introductions", "introductions", "text", "Say hi 👋"),
            ("off-topic", "off-topic", "text", "Pets, plants, photos and coffee"),
            ("show-and-tell", "show-and-tell", "media", "Pictures of what you made, saw or set up"),
        ],
    ),
    (
        "Projects",
        [
            ("flaq", "flaq", "text", "The Flaq Server and apps: feedback, ideas, testing"),
            ("flatout", "flatout", "text", "Flatout, the homepage and repository for your app"),
            ("design", "design", "text", "Icons, colors, mockups"),
            ("help", "help", "forum", "One post per question. Mark it Solved when it is."),
            ("team", "team", "text", "The Hyprlab team"),
        ],
    ),
    (
        "Voice",
        [
            ("lounge", "Lounge", "voice", ""),
            ("coworking", "Coworking", "voice", ""),
            ("town-hall", "Town Hall", "stage", "Community calls"),
        ],
    ),
]
PRIVATE = {"team"}
FORUM_TAGS = [
    ("Question", "❓"), ("Bug", "🐛"), ("Server", "🖥️"), ("Desktop app", "💻"), ("Calls", "📞"), ("Solved", "✅"),
]  # fmt: skip


@dataclass
class Town:
    url: str
    people: dict[str, Person] = field(default_factory=dict)
    ids: dict[str, int] = field(default_factory=dict)  # handle: user id
    channels: dict[str, int] = field(default_factory=dict)  # key: conversation id
    tags: dict[int, dict[str, int]] = field(default_factory=dict)  # forum: name: tag id

    @property
    def viewer(self) -> Person:
        return self.people[VIEWER]


def person(url: str, handle: str, csrf: str = "") -> Person:
    return Person(RequestsTransport(requests.Session(), url, csrf), f"{handle}@{DOMAIN}", PASSWORD)


def upload(p: Person, path: str, data: bytes, name: str = "image.png", field_name: str = "file") -> dict:
    return p.ok("POST", path, files={field_name: (io.BytesIO(data), name)})


def server(town: Town, assets: Path) -> None:
    """The owner through the setup wizard, then the server's name and picture."""
    http = requests.Session()
    csrf = CSRF_RE.search(http.get(town.url + "/admin/login").text)[1]
    owner = Person(RequestsTransport(http, town.url, csrf), f"{VIEWER}@{DOMAIN}", PASSWORD)
    auth, _ = owner.auth()
    name = next(m[1] for m in MEMBERS if m[0] == VIEWER)
    owner.ok(
        "POST", "/setup", {"username": owner.email, "name": name, "auth": auth, "registration_open": True}
    )
    owner.login()
    town.people[VIEWER], town.ids[VIEWER] = owner, owner.id
    owner.ok("POST", "/admin/server/name", {"name": "Hyprlab"})
    upload(owner, "/admin/server/icon", (assets / "hyprlab-icon").read_bytes(), "icon.webp")


def accounts(town: Town, assets: Path) -> None:
    """Everyone else, made as an app makes them, with a picture and a profile."""
    for handle, name, face, _roles, extras in MEMBERS:
        if handle != VIEWER:
            p = person(town.url, handle).register(name)
            town.people[handle], town.ids[handle] = p, p.id
        profile(town.people[handle], assets, face, extras)


def profile(p: Person, assets: Path, face: int | None, extras: dict) -> None:
    if face:
        upload(p, "/api/v1/me/avatar", (assets / "faces" / f"face{face:02d}.jpg").read_bytes(), "me.jpg")
    body = {k: extras[k] for k in ("pronouns", "bio") if k in extras}
    if "accent" in extras:
        body["accent_color"] = extras["accent"]
    if body:
        p.ok("PATCH", "/api/v1/me", body)
    if "status" in extras:
        emoji, text = extras["status"]
        p.ok("PUT", "/api/v1/me/status", {"emoji": emoji, "text": text, "minutes": None})


def roles(town: Town) -> None:
    """The roles, highest first, given out; the Team are admins too."""
    owner = town.viewer
    # The Team heads the member list, not the Admin role its members also hold.
    admin = next(r for r in owner.ok("GET", "/api/v1/roles")["roles"] if r.get("admin"))
    owner.ok("PATCH", f"/api/v1/roles/{admin['id']}", {"hoist": False})
    made = {}
    # Each new role goes just above @everyone, under those made before it.
    for key, (name, color, hoist) in ROLES.items():
        made[key] = owner.ok("POST", "/api/v1/roles", {"name": name, "color": color, "hoist": hoist})["role"][
            "id"
        ]
    for handle, _name, _face, keys, _extras in MEMBERS:
        if keys:
            # Added to what they hold: the owner keeps the Owner and Admin roles.
            held = owner.ok("GET", f"/api/v1/users/{town.ids[handle]}")["user"].get("role_ids", [])
            wanted = held + [made[k] for k in keys]
            owner.ok("PUT", f"/api/v1/users/{town.ids[handle]}/roles", {"role_ids": wanted})
        if "team" in keys and handle != VIEWER:
            owner.ok("POST", f"/admin/users/{town.ids[handle]}/toggle-admin", {})


def emoji(town: Town, assets: Path) -> None:
    for name, file in (("hyprlab", "hyprlab-icon"), ("flaq", "flaq-icon.png")):
        image = (io.BytesIO((assets / file).read_bytes()), file)
        town.viewer.ok("POST", "/api/v1/emoji", files={"name": name, "image": image})


def channels(town: Town) -> None:
    """Categories in order, each with its channels in order."""
    owner = town.viewer
    existing = {c["name"]: c["id"] for c in owner.ok("GET", "/api/v1/channels")["channels"]}
    owner.ok("PATCH", f"/api/v1/conversations/{existing['random']}", {"name": "off-topic"})
    existing["off-topic"] = existing.pop("random")
    layout = []
    for category, entries in CHANNELS:
        cat_id = owner.ok("POST", "/api/v1/categories", {"name": category})["category"]["id"]
        ids = [channel(town, cat_id, existing, entry) for entry in entries]
        layout.append({"id": cat_id, "channel_ids": ids})
    owner.ok("PUT", "/api/v1/layout", {"categories": layout, "uncategorized": []})


def channel(town: Town, cat_id: int, existing: dict, entry: tuple) -> int:
    key, name, kind, topic = entry
    owner = town.viewer
    if key in existing:
        conv_id = existing[key]
    else:
        body = {
            "name": name,
            "purpose": topic,
            "channel_type": kind,
            "category_id": cat_id,
            "private": key in PRIVATE,
        }
        if key in PRIVATE:
            body["member_ids"] = [town.ids[m[0]] for m in MEMBERS if "team" in m[3]]
        conv_id = owner.ok("POST", "/api/v1/channels", body)["conversation"]["id"]
    if topic and kind not in ("voice", "stage"):
        owner.ok("PATCH", f"/api/v1/conversations/{conv_id}", {"topic": topic})
    if kind == "forum":
        tags = [{"name": n, "emoji": e} for n, e in FORUM_TAGS]
        made = owner.ok("PUT", f"/api/v1/conversations/{conv_id}/tags", {"tags": tags})
        town.tags[conv_id] = {t["name"]: t["id"] for t in made.get("tags", [])}
    town.channels[key] = conv_id
    return conv_id


def friends(people: dict[str, Person], ids: dict[str, int]) -> None:
    """Friendships, each asked by one and accepted by the other, and requests left waiting."""
    pairs = [(VIEWER, h) for h in FRIENDS] + PAIRS
    for asker, answerer in pairs:
        people[asker].ok("PUT", f"/api/v1/relationships/{ids[answerer]}", {"type": "friend"})
        people[answerer].ok("PUT", f"/api/v1/relationships/{ids[asker]}", {"type": "friend"})
    for handle in REQUESTS:
        people[handle].ok("PUT", f"/api/v1/relationships/{ids[VIEWER]}", {"type": "friend"})


def build(url: str, assets: Path) -> Town:
    town = Town(url.rstrip("/"))
    server(town, assets)
    accounts(town, assets)
    roles(town)
    emoji(town, assets)
    channels(town)
    friends(town.people, town.ids)
    town.viewer.ok("POST", "/admin/registration", {"open": False})
    return town
