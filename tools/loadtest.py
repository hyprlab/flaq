"""Load test: many clients on sockets, some of them posting, and how long a
message takes to reach everyone, end-to-end encrypted as real apps are.

    .venv/bin/python tools/loadtest.py http://127.0.0.1:8000 --clients 300 \\
        --duration 30 --rate 10

What it does, against a running Tack server:

1. Makes (or reuses) N accounts, loadtest-0001@example.com and on, with
   --password. A fresh install is set up first, with the --admin account. New
   accounts are made with the admin's token through /admin/users, so
   registration may be closed. Every account signs in for a bearer token with
   the secret derived from the password, and makes its keys the first time
   (tools/loadtest_accounts.py).
2. Starts a fresh epoch of #general's key, wrapped for every member, and has
   each account open its own envelope.
3. Opens N sockets on /api/v1/ws with those tokens and waits for each hello
   (the connect time).
4. For --duration seconds posts --rate messages a second into #general,
   spread over --senders of the clients (a share, default 0.1), each sealed
   with tools/tackcrypto.py: the server only ever sees ciphertext.
5. Times each message from just before its POST to its message.new on every
   other socket, and reports p50/p95/p99 of those deliveries, of the time
   until the last socket had it, and of the POST itself; plus connect times,
   deliveries missed, and errors. A --sample share of deliveries is opened by
   the receiving account with its own key, signature checked, to prove real
   ciphertext arrived. --json prints the same as one JSON object.

Everything runs in one process under gevent (a greenlet per socket), so it
needs only the project's .venv. Raise the open-file limit for big runs
(``ulimit -n 4096``). Signing in derives each account's key from its password
at the server's cost (KDF_ITERATIONS), which takes a while for hundreds of
accounts; a test server may set it lower. The accounts stay; a second run
reuses them.
"""

from gevent import monkey

monkey.patch_all()

import argparse  # noqa: E402
import contextlib  # noqa: E402
import json  # noqa: E402
import random  # noqa: E402
import statistics  # noqa: E402
import time  # noqa: E402
from collections import defaultdict  # noqa: E402

import gevent  # noqa: E402
import requests  # noqa: E402
import tackcrypto as tc  # noqa: E402
from gevent.pool import Pool  # noqa: E402
from loadtest_accounts import Account, Server, accounts, new_epoch, open_keys  # noqa: E402
from simple_websocket import Client, ConnectionClosed  # noqa: E402

GRACE = 10.0  # seconds to wait for stragglers after the last post


class Stats:
    def __init__(self):
        self.sent: dict[str, float] = {}  # a message's nonce -> monotonic time before the POST
        self.texts: dict[str, str] = {}  # a message's nonce -> what it says
        self.post_ms: list[float] = []
        self.delivery_ms: list[float] = []
        self.received: dict[str, int] = defaultdict(int)
        self.last_ms: dict[str, float] = {}
        self.expected: dict[str, int] = {}
        self.connect_ms: list[float] = []
        self.opened = 0
        self.errors: dict[str, int] = defaultdict(int)

    def error(self, kind: str) -> None:
        self.errors[kind] += 1


def percentiles(values: list[float]) -> dict:
    if not values:
        return {"n": 0}
    cuts = statistics.quantiles(values, n=100, method="inclusive") if len(values) > 1 else values * 99
    return {
        "n": len(values),
        "p50": round(cuts[49], 1),
        "p95": round(cuts[94], 1),
        "p99": round(cuts[98], 1),
        "max": round(max(values), 1),
    }


class Room:
    """#general as the run uses it: its id, the epoch, and the signing keys
    receivers check senders against."""

    def __init__(self, conv_id: int, epoch: int, signers: dict, sample: float):
        self.id, self.epoch, self.signers, self.sample = conv_id, epoch, signers, sample


class Socket:
    def __init__(self, server: Server, account: Account, room: Room, stats: Stats):
        self.server, self.account, self.room, self.stats = server, account, room, stats
        self.ws = None

    def open(self) -> bool:
        url = self.server.base.replace("http", "ws", 1) + "/api/v1/ws?client=loadtest"
        start = time.monotonic()
        try:
            self.ws = Client.connect(url, headers=self.account.headers)
            hello = json.loads(self.ws.receive(timeout=60) or "{}")
        except Exception:
            self.stats.error("connect")
            return False
        if hello.get("type") != "hello":
            self.stats.error("no hello")
            return False
        self.stats.connect_ms.append((time.monotonic() - start) * 1000)
        return True

    def listen(self) -> None:
        while True:
            try:
                raw = self.ws.receive()
            except ConnectionClosed:
                self.stats.error("socket closed by the server")
                return
            if raw is not None and '"message.new"' in raw:
                self.arrived(json.loads(raw)["message"])

    def arrived(self, message: dict) -> None:
        nonce = (message.get("cipher") or {}).get("iv")
        start = self.stats.sent.get(nonce)
        if start is None or message["user_id"] == self.account.id:
            return
        ms = (time.monotonic() - start) * 1000
        self.stats.delivery_ms.append(ms)
        self.stats.received[nonce] += 1
        self.stats.last_ms[nonce] = ms
        if random.random() < self.room.sample:
            self.check(message, self.stats.texts[nonce])

    def check(self, message: dict, text: str) -> None:
        """Open the message with this account's own key, as its app would."""
        cipher = message["cipher"]
        try:
            signer = self.room.signers[(message["user_id"], cipher["kv"])]
            payload = tc.open_message(cipher, self.account.secret, self.room.id, message["user_id"], signer)
        except (KeyError, tc.Refused):
            self.stats.error("did not open")
            return
        if payload.get("text") == text:
            self.stats.opened += 1
        else:
            self.stats.error("opened to the wrong text")


def sealed(sender: Account, room: Room, text: str) -> dict:
    """A message's body as the web client sends it (static/js/outgoing.js)."""
    payload = {"text": text, "kind": "text", "files": []}
    search = tc.keys_for(sender.secret, room.id, room.epoch)[1]
    return {
        "cipher": tc.seal(
            payload, sender.secret, room.id, room.epoch, sender.id, sender.identity, sender.version
        ),
        "tokens": tc.index_tokens(text, search),
        "mentions": [],
        "mention_all": None,
    }


def post(server: Server, sender: Account, room: Room, seq: int, live: int, stats: Stats) -> None:
    text = f"Load test message lt{seq}"
    body = sealed(sender, room, text)
    nonce = body["cipher"]["iv"]
    stats.expected[nonce], stats.texts[nonce] = live - 1, text
    stats.sent[nonce] = start = time.monotonic()
    url = f"{server.base}/api/v1/conversations/{room.id}/messages"
    try:
        resp = requests.post(url, json=body, headers=sender.headers, timeout=60)
        ok = resp.status_code == 201
    except requests.RequestException:
        ok = False
    if ok:
        stats.post_ms.append((time.monotonic() - start) * 1000)
    else:
        stats.error("post")
        stats.expected.pop(nonce, None)


def run_posts(server: Server, senders: list[Account], room: Room, live: int, args, stats: Stats) -> int:
    """Post at the rate for the duration; each POST in its own greenlet."""
    gap, seq, posts = 1.0 / args.rate, 0, []
    start = time.monotonic()
    while time.monotonic() - start < args.duration:
        sender = senders[seq % len(senders)]
        posts.append(gevent.spawn(post, server, sender, room, seq, live, stats))
        seq += 1
        gevent.sleep(max(0.0, start + seq * gap - time.monotonic()))
    gevent.joinall(posts, timeout=60)
    return seq


def report(stats: Stats, args, opened: int, posted: int, keyed: int) -> dict:
    expected = sum(stats.expected.values())
    return {
        "clients": args.clients,
        "keys_opened": keyed,
        "sockets_open": opened,
        "messages_posted": posted,
        "rate_per_s": args.rate,
        "connect_ms": percentiles(stats.connect_ms),
        "post_ms": percentiles(stats.post_ms),
        "delivery_ms": percentiles(stats.delivery_ms),
        "everyone_had_it_ms": percentiles([stats.last_ms[m] for m in stats.expected if m in stats.last_ms]),
        "deliveries_expected": expected,
        "deliveries_missed": expected - sum(stats.received[m] for m in stats.expected),
        "deliveries_opened": stats.opened,
        "errors": dict(stats.errors),
    }


def show(result: dict) -> None:
    for key, value in result.items():
        if isinstance(value, dict) and "n" in value:
            figures = "  ".join(f"{k} {v}" for k, v in value.items())
            print(f"{key:>20}: {figures}")
        else:
            print(f"{key:>20}: {value}")


def options() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("base_url")
    parser.add_argument("--clients", type=int, default=300)
    parser.add_argument("--duration", type=float, default=30, help="seconds of posting")
    parser.add_argument("--rate", type=float, default=10, help="messages a second, in total")
    parser.add_argument("--senders", type=float, default=0.1, help="share of clients that post")
    parser.add_argument("--sample", type=float, default=0.02, help="share of deliveries opened and checked")
    parser.add_argument("--password", default="loadtest-password")
    parser.add_argument("--admin", default="loadtest-admin@example.com:loadtest-password")
    parser.add_argument("--concurrency", type=int, default=50, help="sign-ins and connects at once")
    parser.add_argument("--json", action="store_true")
    return parser.parse_args()


def keyed_room(server: Server, people: list[Account], args) -> tuple[Room, int]:
    """#general with a fresh epoch every account has opened its envelope of."""
    conv_id = server.general(people[0])
    epoch = new_epoch(server, people[0], conv_id)
    signers = server.signers(people[0])
    return Room(conv_id, epoch, signers, args.sample), open_keys(
        server, people, conv_id, epoch, signers, args
    )


def main() -> None:
    args = options()
    server, stats = Server(args.base_url, args.password), Stats()
    people = accounts(server, args)
    room, keyed = keyed_room(server, people, args)
    sockets = [Socket(server, account, room, stats) for account in people if account.secret]
    opened = [
        s for s, ok in zip(sockets, Pool(args.concurrency).imap(Socket.open, sockets), strict=True) if ok
    ]
    listeners = [gevent.spawn(s.listen) for s in opened]
    gevent.sleep(2)  # let the presence announcements of the connect settle
    senders = [s.account for s in opened[: max(1, int(len(opened) * args.senders))]]
    posted = run_posts(server, senders, room, len(opened), args, stats) if opened else 0
    deadline = time.monotonic() + GRACE
    while time.monotonic() < deadline and sum(stats.received.values()) < sum(stats.expected.values()):
        gevent.sleep(0.1)
    result = report(stats, args, len(opened), posted, keyed)
    gevent.killall(listeners)
    for s in opened:
        with contextlib.suppress(Exception):
            s.ws.close()
    if args.json:
        print(json.dumps(result, indent=2))
    else:
        show(result)


if __name__ == "__main__":
    main()
