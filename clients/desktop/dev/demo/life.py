#!/usr/bin/env python3
"""Keeps the demo Hyprlab community looking alive (seed.py made it): the
members people.ONLINE names stay connected, each shown online, idle or do not
disturb, and now and then one of them is typing in #general. Runs until
stopped, reconnecting whoever drops.

    podman compose up -d life      (or: python life.py --url http://127.0.0.1:8190)
"""

import argparse
import json
import random
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parents[3] / "tools")]

from community import person  # noqa: E402
from people import ONLINE  # noqa: E402
from simple_websocket import Client, ConnectionClosed  # noqa: E402

TYPERS = ["sofia", "kai", "chloe", "tala"]


class Member:
    def __init__(self, url: str, handle: str, shown: str):
        self.url, self.handle, self.shown = url, handle, shown
        self.p = person(url, handle).login()
        self.p.ok("PUT", "/api/v1/me/presence", {"presence": shown})
        self.ws = None
        self.lock = threading.Lock()

    def send(self, event: dict) -> None:
        with self.lock:
            if self.ws:
                try:
                    self.ws.send(json.dumps(event))
                except ConnectionClosed:
                    self.ws = None

    def connect(self) -> None:
        url = self.url.replace("http", "ws", 1) + "/api/v1/ws?client=demo"
        ws = Client.connect(url, headers={"Authorization": f"Bearer {self.p.call.token}"})
        with self.lock:
            self.ws = ws
        if self.shown == "idle":
            self.send({"type": "idle", "idle": True})

    def run(self) -> None:
        """Connected for good: answering pings, and again after a drop."""
        while True:
            try:
                self.connect()
                while self.ws:
                    raw = self.ws.receive(timeout=30)
                    if raw and '"ping"' in raw:
                        self.send({"type": "pong"})
                    elif raw is None:
                        self.send({"type": "ping"})
            except (ConnectionClosed, OSError):
                pass
            with self.lock:
                self.ws = None
            time.sleep(5)


def typing(members: dict[str, Member], general: int) -> None:
    """Someone typing in #general for a few seconds, every half minute or so."""
    rand = random.Random()
    while True:
        who = members.get(rand.choice(TYPERS))
        if who:
            for _ in range(rand.randint(3, 6)):
                who.send({"type": "typing", "conversation_id": general, "thread_id": None})
                time.sleep(3)
        time.sleep(rand.randint(10, 30))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--url", default="http://flaq:8000")
    url = parser.parse_args().url
    members = {h: Member(url, h, shown) for h, shown in ONLINE.items()}
    for m in members.values():
        threading.Thread(target=m.run, daemon=True).start()
    first = next(iter(members.values())).p
    general = next(c["id"] for c in first.ok("GET", "/api/v1/channels")["channels"] if c["name"] == "general")
    print(f"{len(members)} members online", flush=True)
    typing(members, general)


if __name__ == "__main__":
    main()
