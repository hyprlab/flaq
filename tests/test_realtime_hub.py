"""The hub of open sockets, and the local and Redis brokers."""

import json
import threading
import time
import types

import fakeredis
import pytest

from tack import broker as broker_mod
from tack.broker import CHANNEL, STALE, WORKER_ID, LocalBroker, RedisBroker, make_broker
from tack.hub import QUEUE_LIMIT, Connection, Hub

from .core_support import drain


def test_first_and_last_connection():
    hub = Hub()
    a1, a2, b = Connection(1), Connection(1), Connection(2)
    assert hub.add(a1) is True and hub.add(a2) is False and hub.add(b) is True
    assert hub.user_ids() == {1, 2} and hub.count() == 3
    assert hub.remove(a1) is False
    assert hub.remove(a2) is True
    assert hub.remove(a2) is False  # already gone
    assert hub.user_ids() == {2} and hub.count() == 1


def test_deliver_to_all_and_some():
    hub = Hub()
    a, b, c = Connection(1), Connection(2), Connection(3)
    for conn in (a, b, c):
        hub.add(conn)
    hub.deliver([1, 3, 99], '{"n":1}')
    hub.deliver(None, '{"n":2}')
    assert drain(a) == [{"n": 1}, {"n": 2}]
    assert drain(b) == [{"n": 2}]
    assert drain(c) == [{"n": 1}, {"n": 2}]


def test_a_slow_client_is_cut_off_when_its_queue_fills():
    hub, slow, quick = Hub(), Connection(1), Connection(2)
    hub.add(slow)
    hub.add(quick)
    for n in range(QUEUE_LIMIT):
        hub.deliver([1], str(n))
    assert not slow.closed.is_set()
    hub.deliver(None, "one too many")
    assert slow.closed.is_set() and slow.queue.qsize() == QUEUE_LIMIT
    hub.deliver(None, "after")  # dropped, not queued
    assert slow.queue.qsize() == QUEUE_LIMIT
    assert [quick.queue.get_nowait() for _ in range(2)] == ["one too many", "after"]


def test_local_broker_publishes_compact_json():
    hub = Hub()
    conn = Connection(1)
    hub.add(conn)
    LocalBroker(hub).publish({1}, {"type": "x", "n": 1})
    assert conn.queue.get_nowait() == '{"type":"x","n":1}'


class Clock:
    def __init__(self, monkeypatch):
        self.now = time.time()
        monkeypatch.setattr(broker_mod.time, "time", lambda: self.now)


@pytest.fixture()
def clock(monkeypatch):
    return Clock(monkeypatch)


def fake_redis_broker(server) -> RedisBroker:
    broker = RedisBroker(Hub(), "redis://localhost:6379/0")
    broker.redis = fakeredis.FakeRedis(server=server)
    return broker


@pytest.fixture(params=["local", "redis"])
def broker(request):
    if request.param == "local":
        return LocalBroker(Hub())
    return fake_redis_broker(fakeredis.FakeServer())


def test_presence_touch_online_release(broker, clock):
    broker.touch([1, 2])
    broker.touch([])
    assert broker.online() == {1, 2}
    broker.release(1)
    assert broker.online() == {2}
    clock.now += STALE + 1
    assert broker.online() == set()
    assert broker.reap() == {2}
    assert broker.reap() == set()


def test_reap_keeps_who_is_still_confirmed(broker, clock):
    broker.touch([1, 2])
    clock.now += STALE - 5
    broker.touch([2])
    clock.now += 10
    assert broker.online() == {2}
    assert broker.reap() == {1}
    assert broker.online() == {2}


def test_idle_set(broker):
    broker.set_idle(1, True)
    broker.set_idle(2, True)
    broker.set_idle(2, False)
    broker.set_idle(3, False)
    assert broker.idle() == {1}


def test_redis_presence_is_shared_between_workers(clock):
    server = fakeredis.FakeServer()
    here, there = fake_redis_broker(server), fake_redis_broker(server)
    there.redis.zadd(broker_mod.PRESENCE, {"7:other-host-1": clock.now})
    here.touch([7, 8])
    assert there.online() == {7, 8}
    here.release(7)
    assert here.online() == {7, 8}  # the other worker still holds 7
    clock.now += STALE + 1
    here.touch([8])
    # 7's member on the dead worker ages out; only then is 7 offline.
    assert here.reap() == {7}
    assert there.online() == {8}


def test_redis_worker_lock():
    server = fakeredis.FakeServer()
    first, second = fake_redis_broker(server), fake_redis_broker(server)
    assert first.lock("digest", 60) is True
    assert second.lock("digest", 60) is False
    assert first.redis.get("tack:lock:digest").decode() == WORKER_ID
    assert 0 < first.redis.ttl("tack:lock:digest") <= 60
    first.redis.delete("tack:lock:digest")  # as if it expired
    assert second.lock("digest", 60) is True
    assert LocalBroker(Hub()).lock("digest", 60) is True


def wait_for(predicate, timeout: float = 5.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(0.01)
    raise AssertionError("timed out")


def test_redis_publish_reaches_every_worker_through_its_listener():
    server = fakeredis.FakeServer()
    workers = [fake_redis_broker(server) for _ in range(2)]
    inboxes = []
    for n, worker in enumerate(workers):
        a, b = Connection(1), Connection(2)
        worker.hub.add(a if n == 0 else b)
        inboxes.append(a if n == 0 else b)
        worker.start()
    wait_for(lambda: dict(workers[0].redis.pubsub_numsub(CHANNEL))[CHANNEL.encode()] == 2)
    workers[0].publish([2], {"type": "to-two"})
    workers[1].publish(None, {"type": "to-all"})
    wait_for(lambda: inboxes[0].queue.qsize() == 1 and inboxes[1].queue.qsize() == 2)
    assert drain(inboxes[0]) == [{"type": "to-all"}]
    assert drain(inboxes[1]) == [{"type": "to-two"}, {"type": "to-all"}]


def test_the_listener_survives_a_bad_payload(monkeypatch):
    # The broker's own clock only: patching time.sleep itself would set every
    # other test's listener thread spinning.
    monkeypatch.setattr(broker_mod, "time", types.SimpleNamespace(sleep=lambda s: None, time=time.time))
    server = fakeredis.FakeServer()
    worker = fake_redis_broker(server)
    conn = Connection(1)
    worker.hub.add(conn)
    worker.start()
    wait_for(lambda: dict(worker.redis.pubsub_numsub(CHANNEL))[CHANNEL.encode()] == 1)
    for junk in ("not json", "[1]", '{"u": [1]}'):
        worker.redis.publish(CHANNEL, junk)
    worker.publish([1], {"type": "after"})
    wait_for(lambda: conn.queue.qsize() == 1)
    assert json.loads(conn.queue.get_nowait()) == {"type": "after"}


def test_publishing_survives_a_redis_outage(caplog):
    server = fakeredis.FakeServer()
    worker = fake_redis_broker(server)
    server.connected = False
    worker.publish([1], {"type": "message.new"})  # logged, not raised
    assert "could not publish message.new" in caplog.text


def test_make_broker_chooses_by_url():
    assert type(make_broker(Hub(), "")) is LocalBroker
    assert type(make_broker(Hub(), "redis://localhost:6379/0")) is RedisBroker


def test_threads_can_deliver_while_others_add_and_remove():
    hub, errors = Hub(), []

    def churn(uid):
        try:
            for _ in range(200):
                conn = Connection(uid)
                hub.add(conn)
                hub.deliver(None, "x")
                hub.remove(conn)
        except Exception as exc:  # pragma: no cover
            errors.append(exc)

    threads = [threading.Thread(target=churn, args=(uid,)) for uid in range(8)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    assert errors == [] and hub.count() == 0
