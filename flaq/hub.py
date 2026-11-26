"""This process's open sockets, by user.

Each socket gets a bounded queue; the broker puts serialized events on the
queues of the users they are addressed to, and the socket's sender drains
its own. A client too slow to keep up is cut off rather than allowed to grow
the queue without end; it reconnects and catches up over HTTP.
"""

import queue
import threading
from collections import defaultdict

QUEUE_LIMIT = 1000


class Connection:
    def __init__(self, user_id: int, client: str = "web"):
        self.user_id = user_id
        self.client = client
        self.queue: queue.Queue = queue.Queue(maxsize=QUEUE_LIMIT)
        self.closed = threading.Event()

    def put(self, payload: str) -> None:
        if self.closed.is_set():
            return
        try:
            self.queue.put_nowait(payload)
        except queue.Full:
            self.closed.set()


class Hub:
    def __init__(self):
        self._by_user: dict[int, set[Connection]] = defaultdict(set)
        self._lock = threading.Lock()

    def add(self, conn: Connection) -> bool:
        """Register a socket. True if it is the user's first in this process."""
        with self._lock:
            first = not self._by_user[conn.user_id]
            self._by_user[conn.user_id].add(conn)
            return first

    def remove(self, conn: Connection) -> bool:
        """Forget a socket. True if it was the user's last in this process."""
        with self._lock:
            conns = self._by_user.get(conn.user_id)
            if conns is None:
                return False
            conns.discard(conn)
            if conns:
                return False
            del self._by_user[conn.user_id]
            return True

    def user_ids(self) -> set[int]:
        with self._lock:
            return set(self._by_user)

    def count(self) -> int:
        with self._lock:
            return sum(len(c) for c in self._by_user.values())

    def deliver(self, user_ids, payload: str) -> None:
        """Queue payload for these users' sockets here; None means everyone."""
        with self._lock:
            if user_ids is None:
                targets = [c for conns in self._by_user.values() for c in conns]
            else:
                targets = [c for uid in user_ids for c in self._by_user.get(uid, ())]
        for conn in targets:
            conn.put(payload)
