"""Load test: many clients on sockets, some of them posting, and how long a
message takes to reach everyone.

    .venv/bin/python tools/loadtest.py http://127.0.0.1:8000 --clients 300 \\
        --duration 30 --rate 10

What it does, against a running Tack server:

1. Makes (or reuses) N accounts, loadtest-0001@example.com and on, with
   --password. A fresh install is set up first, with the --admin account. New
   accounts are made with the admin's token through /admin/users, so
   registration may be closed; every account then gets a bearer token.
2. Opens N sockets on /api/v1/ws with those tokens and waits for each hello
   (the connect time).
3. For --duration seconds posts --rate messages a second into #general,
   spread over --senders of the clients (a share, default 0.1).
4. Times each message from just before its POST to its message.new on every
   other socket, and reports p50/p95/p99 of those deliveries, of the time
   until the last socket had it, and of the POST itself; plus connect times,
   deliveries missed, and errors. --json prints the same as one JSON object.

Everything runs in one process under gevent (a greenlet per socket), so it
needs only the project's .venv. Raise the open-file limit for big runs
(``ulimit -n 4096``). The accounts stay; a second run reuses them.
"""

from gevent import monkey

monkey.patch_all()

import argparse  # noqa: E402
import contextlib  # noqa: E402
import json  # noqa: E402
import statistics  # noqa: E402
import time  # noqa: E402
from collections import defaultdict  # noqa: E402

import gevent  # noqa: E402
import requests  # noqa: E402
from gevent.pool import Pool  # noqa: E402
from simple_websocket import Client, ConnectionClosed  # noqa: E402

GRACE = 10.0  # seconds to wait for stragglers after the last post


class Stats:
    def __init__(self):
        self.sent: dict[str, float] = {}  # marker -> monotonic time before the POST
        self.post_ms: list[float] = []
        self.delivery_ms: list[float] = []
        self.received: dict[str, int] = defaultdict(int)
        self.last_ms: dict[str, float] = {}
        self.expected: dict[str, int] = {}
        self.connect_ms: list[float] = []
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


class Server:
    def __init__(self, base: str, password: str):
        self.base, self.password = base.rstrip("/"), password

    def token(self, email: str, password: str | None = None) -> str | None:
        body = {"email": email, "password": password or self.password, "device": "loadtest"}
        resp = requests.post(self.base + "/api/v1/auth/token", json=body, timeout=60)
        return resp.json()["token"] if resp.status_code == 201 else None

    def set_up(self, admin: str, password: str) -> None:
        """Run the setup wizard if this is a fresh install."""
        http = requests.Session()
        page = http.get(self.base + "/login", timeout=30)
        if "/setup" not in page.url:
            return
        csrf = page.text.split('name="csrf" content="', 1)[1].split('"', 1)[0]
        body = {"username": admin, "password": password, "name": "Load Admin", "worker_minutes": 0}
        http.post(self.base + "/setup", json=body, headers={"X-CSRF": csrf}, timeout=60).raise_for_status()

    def create(self, admin_token: str, email: str, name: str) -> None:
        body = {"username": email, "password": self.password, "name": name}
        headers = {"Authorization": f"Bearer {admin_token}"}
        resp = requests.post(self.base + "/admin/users", json=body, headers=headers, timeout=60)
        if resp.status_code not in (200, 409):
            raise RuntimeError(f"could not make {email}: {resp.status_code} {resp.text[:200]}")

    def general(self, token: str) -> int:
        headers = {"Authorization": f"Bearer {token}"}
        convs = requests.get(self.base + "/api/v1/conversations", headers=headers, timeout=60).json()
        return next(c["id"] for c in convs["conversations"] if c["name"] == "general")


def accounts(server: Server, args) -> list[str]:
    """A bearer token for each of the N accounts, making those missing."""
    admin_email, _, admin_password = args.admin.partition(":")
    server.set_up(admin_email, admin_password)
    admin_token = None

    def one(n: int) -> str:
        nonlocal admin_token
        email = f"loadtest-{n:04d}@example.com"
        token = server.token(email)
        if token is None:
            admin_token = admin_token or server.token(admin_email, admin_password)
            if admin_token is None:
                raise SystemExit(
                    f"Could not sign in as the admin {admin_email}; pass --admin EMAIL:PASSWORD."
                )
            server.create(admin_token, email, f"Load Test {n}")
            token = server.token(email)
        return token

    return list(Pool(args.concurrency).imap(one, range(1, args.clients + 1)))


class Socket:
    def __init__(self, server: Server, token: str, stats: Stats):
        self.server, self.token, self.stats = server, token, stats
        self.ws = None
        self.user_id = 0

    def open(self) -> bool:
        url = self.server.base.replace("http", "ws", 1) + "/api/v1/ws?client=loadtest"
        start = time.monotonic()
        try:
            self.ws = Client.connect(url, headers={"Authorization": f"Bearer {self.token}"})
            hello = json.loads(self.ws.receive(timeout=60) or "{}")
        except Exception:
            self.stats.error("connect")
            return False
        if hello.get("type") != "hello":
            self.stats.error("no hello")
            return False
        self.user_id = hello["user_id"]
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
        marker = message["text"].rsplit(" ", 1)[-1]
        start = self.stats.sent.get(marker)
        if start is None or message["user_id"] == self.user_id:
            return
        ms = (time.monotonic() - start) * 1000
        self.stats.delivery_ms.append(ms)
        self.stats.received[marker] += 1
        self.stats.last_ms[marker] = ms


def post(server: Server, sender: Socket, conv_id: int, seq: int, live: int, stats: Stats) -> None:
    marker = f"lt{seq}"
    stats.expected[marker] = live - 1
    stats.sent[marker] = start = time.monotonic()
    url = f"{server.base}/api/v1/conversations/{conv_id}/messages"
    headers = {"Authorization": f"Bearer {sender.token}"}
    try:
        resp = requests.post(url, json={"text": f"Load test message {marker}"}, headers=headers, timeout=60)
        ok = resp.status_code == 201
    except requests.RequestException:
        ok = False
    if ok:
        stats.post_ms.append((time.monotonic() - start) * 1000)
    else:
        stats.error("post")
        stats.expected.pop(marker, None)


def run_posts(server: Server, senders: list[Socket], live: int, args, stats: Stats) -> int:
    """Post at the rate for the duration; each POST in its own greenlet."""
    conv_id = server.general(senders[0].token)
    gap, seq, posts = 1.0 / args.rate, 0, []
    start = time.monotonic()
    while time.monotonic() - start < args.duration:
        sender = senders[seq % len(senders)]
        posts.append(gevent.spawn(post, server, sender, conv_id, seq, live, stats))
        seq += 1
        gevent.sleep(max(0.0, start + seq * gap - time.monotonic()))
    gevent.joinall(posts, timeout=60)
    return seq


def report(stats: Stats, args, opened: int, posted: int) -> dict:
    expected = sum(stats.expected.values())
    return {
        "clients": args.clients,
        "sockets_open": opened,
        "messages_posted": posted,
        "rate_per_s": args.rate,
        "connect_ms": percentiles(stats.connect_ms),
        "post_ms": percentiles(stats.post_ms),
        "delivery_ms": percentiles(stats.delivery_ms),
        "everyone_had_it_ms": percentiles([stats.last_ms[m] for m in stats.expected if m in stats.last_ms]),
        "deliveries_expected": expected,
        "deliveries_missed": expected - sum(stats.received[m] for m in stats.expected),
        "errors": dict(stats.errors),
    }


def show(result: dict) -> None:
    for key, value in result.items():
        if isinstance(value, dict) and "n" in value:
            figures = "  ".join(f"{k} {v}" for k, v in value.items())
            print(f"{key:>20}: {figures}")
        else:
            print(f"{key:>20}: {value}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("base_url")
    parser.add_argument("--clients", type=int, default=300)
    parser.add_argument("--duration", type=float, default=30, help="seconds of posting")
    parser.add_argument("--rate", type=float, default=10, help="messages a second, in total")
    parser.add_argument("--senders", type=float, default=0.1, help="share of clients that post")
    parser.add_argument("--password", default="loadtest-password")
    parser.add_argument("--admin", default="loadtest-admin@example.com:loadtest-password")
    parser.add_argument("--concurrency", type=int, default=50, help="sign-ins and connects at once")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()

    server, stats = Server(args.base_url, args.password), Stats()
    tokens = accounts(server, args)
    sockets = [Socket(server, token, stats) for token in tokens]
    opened = [
        s for s, ok in zip(sockets, Pool(args.concurrency).imap(Socket.open, sockets), strict=True) if ok
    ]
    listeners = [gevent.spawn(s.listen) for s in opened]
    gevent.sleep(2)  # let the presence announcements of the connect settle
    senders = opened[: max(1, int(len(opened) * args.senders))]
    posted = run_posts(server, senders, len(opened), args, stats) if opened else 0
    deadline = time.monotonic() + GRACE
    while time.monotonic() < deadline and sum(stats.received.values()) < sum(stats.expected.values()):
        gevent.sleep(0.1)
    result = report(stats, args, len(opened), posted)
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
