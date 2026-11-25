"""Getting events to every web worker, and keeping track of who is online.

Two brokers with one interface. ``LocalBroker`` keeps everything in this
process, for development, tests and a single-worker install. ``RedisBroker``
publishes each event on one Redis channel that every worker subscribes to,
and keeps presence in a sorted set, so any number of workers (or machines)
share one picture. ``REDIS_URL`` chooses.

Presence is kept per socket-holding worker: a member "user:worker" with the
time it was last confirmed. A user is online while any worker holds them. A
worker that dies stops confirming, and its members age out after STALE seconds.
"""

import contextlib
import json
import logging
import os
import socket
import threading
import time

log = logging.getLogger(__name__)

CHANNEL = "tack:events"
PRESENCE = "tack:presence"
IDLE = "tack:idle"
STALE = 75
WORKER_ID = f"{socket.gethostname()}-{os.getpid()}"


def _member(user_id: int) -> str:
    return f"{user_id}:{WORKER_ID}"


def _users(members) -> set[int]:
    return {int(str(m.decode() if isinstance(m, bytes) else m).split(":", 1)[0]) for m in members}


class LocalBroker:
    def __init__(self, hub):
        self.hub = hub
        self._seen: dict[str, float] = {}
        self._idle: set[int] = set()
        self._lock = threading.Lock()

    def publish(self, user_ids, event: dict) -> None:
        self.hub.deliver(
            None if user_ids is None else list(user_ids), json.dumps(event, separators=(",", ":"))
        )

    def start(self, on_event=None) -> None:
        """Nothing to listen to: publish() delivers directly."""

    # ——— presence ———
    def touch(self, user_ids) -> None:
        now = time.time()
        with self._lock:
            for uid in user_ids:
                self._seen[_member(uid)] = now

    def release(self, user_id: int) -> None:
        with self._lock:
            self._seen.pop(_member(user_id), None)

    def online(self) -> set[int]:
        cutoff = time.time() - STALE
        with self._lock:
            return _users(m for m, t in self._seen.items() if t >= cutoff)

    def reap(self) -> set[int]:
        """Drop members not confirmed lately; the users that leaves offline."""
        cutoff = time.time() - STALE
        with self._lock:
            stale = [m for m, t in self._seen.items() if t < cutoff]
            for m in stale:
                del self._seen[m]
        return _users(stale) - self.online()

    def set_idle(self, user_id: int, idle: bool) -> None:
        with self._lock:
            (self._idle.add if idle else self._idle.discard)(user_id)

    def idle(self) -> set[int]:
        with self._lock:
            return set(self._idle)

    def lock(self, name: str, seconds: int) -> bool:
        return True


class RedisBroker(LocalBroker):
    def __init__(self, hub, url: str):
        super().__init__(hub)
        import redis

        self.redis = redis.Redis.from_url(url)

    def publish(self, user_ids, event: dict) -> None:
        """Best effort: the change is already committed, and a client that
        misses the event catches up over HTTP when its socket reconnects. A
        Redis outage must not turn a saved message into an error the poster
        retries (and so posts twice)."""
        payload = {"u": None if user_ids is None else list(user_ids), "e": event}
        try:
            self.redis.publish(CHANNEL, json.dumps(payload, separators=(",", ":")))
        except redis_errors() as exc:
            log.warning("could not publish %s: %s", event.get("type"), exc)

    def start(self, on_event=None) -> None:
        threading.Thread(target=self._listen, daemon=True, name="tack-broker").start()

    def _listen(self) -> None:
        while True:
            pubsub = self.redis.pubsub(ignore_subscribe_messages=True)
            try:
                pubsub.subscribe(CHANNEL)
                for msg in pubsub.listen():
                    self._deliver(msg["data"])
            except Exception:
                log.exception("lost the Redis subscription; retrying")
                time.sleep(2)
            finally:
                with contextlib.suppress(Exception):
                    pubsub.close()

    def _deliver(self, raw) -> None:
        """One event to this worker's sockets. Something on the channel that
        isn't ours is dropped, not allowed to end the subscription."""
        try:
            data = json.loads(raw)
            self.hub.deliver(data["u"], json.dumps(data["e"], separators=(",", ":")))
        except (ValueError, TypeError, KeyError):
            log.warning("dropped a malformed event from Redis")

    def touch(self, user_ids) -> None:
        ids = list(user_ids)
        if ids:
            now = time.time()
            self.redis.zadd(PRESENCE, {_member(uid): now for uid in ids})

    def release(self, user_id: int) -> None:
        self.redis.zrem(PRESENCE, _member(user_id))

    def online(self) -> set[int]:
        return _users(self.redis.zrangebyscore(PRESENCE, time.time() - STALE, "+inf"))

    def reap(self) -> set[int]:
        stale = self.redis.zrangebyscore(PRESENCE, "-inf", time.time() - STALE)
        mine = [m for m in stale if self.redis.zrem(PRESENCE, m)]
        return _users(mine) - self.online()

    def set_idle(self, user_id: int, idle: bool) -> None:
        (self.redis.sadd if idle else self.redis.srem)(IDLE, user_id)

    def idle(self) -> set[int]:
        return {int(m) for m in self.redis.smembers(IDLE)}

    def lock(self, name: str, seconds: int) -> bool:
        """True for exactly one worker per period: who runs periodic work."""
        return bool(self.redis.set(f"tack:lock:{name}", WORKER_ID, nx=True, ex=seconds))


def redis_errors() -> tuple:
    import redis

    return (redis.RedisError, OSError)


def make_broker(hub, url: str):
    return RedisBroker(hub, url) if url else LocalBroker(hub)
