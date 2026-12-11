#!/usr/bin/env python3
"""Seeds a demo Hyprlab community for screenshots of the desktop app: about
fifty made-up members with generated faces, roles, categories, channels of
every kind, a couple of weeks of conversation (talk.txt) end-to-end encrypted
as the apps seal it, threads, a forum, pictures, a poll, events and direct
messages, then moves it all to when it happened. Run it once, on an empty
Flaq Server, inside its image (for the database driver and the address):

    podman compose run --rm tools python /src/clients/desktop/dev/demo/seed.py

ASSETS holds hyprlab-icon (the server's picture), flaq-icon.png, and faces/
with face01.jpg to face48.jpg; photos/ fills itself from picsum.photos. Sign
in to the server as elena@example.com, password people.PASSWORD. life.py
then keeps some of them online.
"""

import argparse
import os
import sys
from datetime import UTC, datetime, timedelta
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parents[3] / "tools")]

import backdate  # noqa: E402
import community  # noqa: E402
import talk  # noqa: E402
from posting import Poster  # noqa: E402

# How many of each conversation's newest messages the viewer hasn't read.
UNREAD = {"general": 5, "flaq": 2, "off-topic": 2, "team": 1, "priya": 2, "tom": 1, "introductions": 1}


def read_state(town: community.Town, posted: list) -> None:
    """The viewer has read everything but the newest few of some conversations."""
    newest: dict[int, list] = {}
    for p in posted:
        if p.message in p.section.messages:  # not a thread reply
            newest.setdefault(p.conversation_id, []).append(p)
    for conv_id, rows in newest.items():
        keep = UNREAD.get(rows[-1].section.key, 0)
        last = rows[-1 - keep] if keep < len(rows) else rows[0]
        town.viewer.ok("POST", f"/api/v1/conversations/{conv_id}/read", {"message_id": last.id})


def next_weekday(now: datetime, weekday: int, hour: int) -> datetime:
    days = (weekday - now.weekday()) % 7 or 7
    return (now + timedelta(days=days)).replace(hour=hour, minute=0, second=0, microsecond=0)


def events(town: community.Town) -> None:
    now = datetime.now(UTC)
    plans = [
        (
            "Community call",
            "A demo of calls and Go Live, then your questions.",
            next_weekday(now, 3, 18),
            "town-hall",
            [
                "sofia",
                "jordan",
                "chloe",
                "marco",
                "tala",
                "noor",
                "kai",
                "leo",
                "claire",
                "malik",
                "amara",
                "paul",
            ],
        ),
        (
            "Game night",
            "Bring a game, Go Live optional.",
            next_weekday(now, 5, 20),
            "lounge",
            ["kai", "malik", "leo", "tala", "sofia"],
        ),
    ]
    for title, description, starts, key, interested in plans:
        made = town.people["mei"].ok(
            "POST",
            "/api/v1/events",
            {
                "title": title,
                "description": description,
                "starts_at": starts.isoformat(),
                "ends_at": (starts + timedelta(hours=1)).isoformat(),
                "channel_id": town.channels[key],
            },
        )
        event_id = (made.get("event") or made)["id"]
        for handle in interested:
            town.people[handle].ok("PUT", f"/api/v1/events/{event_id}/interested")


def sign_out_tools(viewer) -> None:
    """The viewer's Devices list shows only the apps signed in later: the seed's own sessions go."""
    tokens = viewer.ok("GET", "/api/v1/auth/tokens")["tokens"]
    for token in sorted((t for t in tokens if t["name"] == "tests"), key=lambda t: t["current"]):
        viewer.ok("DELETE", f"/api/v1/auth/tokens/{token['id']}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--url", default="http://flaq:8000")
    parser.add_argument("--assets", type=Path, default=Path("/assets"))
    parser.add_argument("--utc-offset", type=float, default=-5, help="the hours talk.txt's clock is from UTC")
    args = parser.parse_args()
    now = datetime.now(UTC).replace(tzinfo=None) + timedelta(hours=args.utc_offset)
    sections = talk.read(now)
    print("building the community", flush=True)
    town = community.build(args.url, args.assets)
    print(f"posting {sum(len(s.messages) for s in sections)} conversations' messages", flush=True)
    posted = Poster(town, args.assets).run(sections)
    events(town)
    backdate.apply(os.environ["DATABASE_URL"], posted, town.ids, args.utc_offset)
    read_state(town, posted)
    sign_out_tools(town.viewer)
    print(f"done: {len(town.ids)} people, {len(posted)} messages", flush=True)


if __name__ == "__main__":
    main()
