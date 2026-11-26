"""Web Push: the subscription API, the VAPID key, who is notified of a
message (Slack's rules), and forgetting subscriptions that are gone."""

import json

import pytest

from flaq import notify
from flaq.models import PushSubscription, User, db
from flaq.models.base import utcnow

from .core_support import team

ENDPOINT = "https://push.example.com/send/"


@pytest.fixture()
def sent(monkeypatch):
    """Every push sent, as (endpoint, payload dict), sent inline rather than
    from a thread. A subscription whose endpoint ends in a status code gets
    that answer."""
    import pywebpush

    from flaq import push

    calls = []

    class Answer:
        def __init__(self, status):
            self.status_code = status

    def webpush(info, data, **kwargs):
        assert kwargs["vapid_private_key"].endswith(".vapid_key")
        assert kwargs["vapid_claims"]["sub"].startswith("mailto:")
        calls.append((info["endpoint"], json.loads(data)))
        status = info["endpoint"].rsplit("/", 1)[-1]
        if status.isdigit():
            raise pywebpush.WebPushException("refused", response=Answer(int(status)))

    monkeypatch.setattr(pywebpush, "webpush", webpush)
    monkeypatch.setattr(push, "spawn", lambda fn, *args: fn(*args))
    return calls


def subscribe(person, endpoint=None):
    body = {"endpoint": endpoint or ENDPOINT + person.name, "keys": {"p256dh": "BKey", "auth": "secret"}}
    return person.ok("POST", "/api/v1/push/subscription", body)


@pytest.fixture()
def people(app, sent):
    ada, grace, alan = team(app, 3)
    for person in (ada, grace, alan):
        subscribe(person)
    return ada, grace, alan


def pushed_to(sent) -> list[str]:
    return [endpoint.rsplit("/", 1)[-1] for endpoint, _ in sent]


def set_user(app, person, **fields):
    with app.app_context():
        user = db.session.get(User, person.id)
        for key, value in fields.items():
            setattr(user, key, value)
        db.session.commit()


# ——— The key and the subscription API ———


def test_public_key_is_made_once_and_kept(app, tmp_path):
    ada = team(app, 1)[0]
    key = ada.ok("GET", "/api/v1/bootstrap")["push_key"]
    assert key and len(key) == 87 and "=" not in key  # a P-256 point, base64url
    assert (tmp_path / ".vapid_key").read_bytes().startswith(b"-----BEGIN PRIVATE KEY")
    app.extensions.pop("vapid_public")
    assert ada.ok("GET", "/api/v1/bootstrap")["push_key"] == key


def test_subscribe_and_unsubscribe(app):
    ada, grace = team(app, 2)
    subscribe(ada, ENDPOINT + "one")
    subscribe(ada, ENDPOINT + "one")  # again: still one row
    subscribe(grace, ENDPOINT + "two")
    with app.app_context():
        assert {(s.endpoint[-3:], s.user_id) for s in PushSubscription.query} == {
            ("one", ada.id),
            ("two", grace.id),
        }
    # Someone else can't remove yours.
    grace.ok("DELETE", "/api/v1/push/subscription", {"endpoint": ENDPOINT + "one"})
    ada.ok("DELETE", "/api/v1/push/subscription", {"endpoint": ENDPOINT + "one"})
    with app.app_context():
        assert [s.user_id for s in PushSubscription.query] == [grace.id]


def test_subscription_is_checked(app):
    ada = team(app, 1)[0]
    bad = {"endpoint": "http://push.example.com/x", "keys": {"p256dh": "a", "auth": "b"}}
    assert "push subscription" in ada.refused("POST", "/api/v1/push/subscription", bad)
    assert "keys" in ada.refused("POST", "/api/v1/push/subscription", {"endpoint": ENDPOINT})
    signed_out = ada.app.test_client()
    assert signed_out.post("/api/v1/push/subscription", json={}).status_code in (400, 401, 403)


# ——— The rules ———


@pytest.mark.parametrize(
    "level, kw, expected",
    [
        ("all", {}, True),
        ("mentions", {}, False),
        ("mentions", {"named": True}, True),
        ("mentions", {"called": True}, True),
        ("mentions", {"direct": True}, True),
        ("none", {"named": True}, False),
        ("all", {"reply": True}, False),
        ("mentions", {"reply": True, "following": True}, True),
        ("all", {"muted": True}, False),
        ("all", {"muted": True, "called": True}, False),
        ("mentions", {"muted": True, "named": True}, True),
        ("all", {"dnd": True, "named": True, "direct": True}, False),
    ],
)
def test_wanted(level, kw, expected):
    assert notify.wanted(level, **kw) is expected


def test_level_falls_back_to_the_person():
    assert notify.level("mentions", "default") == "mentions"
    assert notify.level("mentions", "all") == "all"
    assert notify.level("all", "none") == "none"


# ——— Who hears of a message ———


def test_mention_notifies_with_title_and_body(app, people, sent):
    ada, grace, alan = people
    general = ada.channel("general")["id"]
    ada.say(general, "plain words")
    assert sent == []  # everyone is at "mentions" by default
    ada.say(general, f"lunch? <@{grace.id}>")
    assert pushed_to(sent) == ["Grace"]
    payload = sent[0][1]
    assert payload["title"] == "#general"
    assert payload["body"] == "Ada: New message"  # the server can't read it
    assert payload["url"] == f"/app/c/{general}"
    assert payload["tag"] == f"conversation-{general}"
    assert (payload["conversation_id"], payload["sender_id"]) == (general, ada.id)


def test_levels(app, people, sent):
    ada, grace, alan = people
    general = ada.channel("general")["id"]
    set_user(app, grace, notify="all")
    alan.ok("PATCH", f"/api/v1/conversations/{general}/membership", {"notify": "all"})
    ada.ok("PATCH", "/api/v1/me", {"notify": "all"})  # the author never hears of their own
    ada.say(general, "news")
    assert sorted(pushed_to(sent)) == ["Alan", "Grace"]
    sent.clear()
    grace.ok("PATCH", f"/api/v1/conversations/{general}/membership", {"notify": "none"})
    ada.say(general, f"more news <@{grace.id}>")
    assert pushed_to(sent) == ["Alan"]


def test_muted_conversation_only_for_direct_mentions(app, people, sent):
    ada, grace, alan = people
    general = ada.channel("general")["id"]
    grace.ok("PATCH", f"/api/v1/conversations/{general}/membership", {"muted": True, "notify": "all"})
    ada.say(general, "<!channel> heads up")
    assert sorted(pushed_to(sent)) == ["Alan"]
    sent.clear()
    ada.say(general, f"<@{grace.id}> you specifically")
    assert pushed_to(sent) == ["Grace"]


def test_mentions_are_what_the_app_declared(app, people, sent):
    ada, grace, alan = people
    general = ada.channel("general")["id"]
    ada.say(general, "no tokens in here", mentions=[alan.id])
    assert pushed_to(sent) == ["Alan"]
    sent.clear()
    ada.say(general, f"<@{grace.id}> named in the text only", mentions=[])
    assert sent == []


def test_paused_notifications(app, people, sent):
    ada, grace, _ = people
    grace.ok("PUT", "/api/v1/me/dnd", {"minutes": 30})
    dm = ada.dm(grace)["id"]
    ada.say(dm, "are you there?")
    assert sent == []
    grace.ok("PUT", "/api/v1/me/dnd", {"minutes": None})
    ada.say(dm, "now?")
    assert pushed_to(sent) == ["Grace"]


def test_direct_and_group_messages_count_as_mentions(app, people, sent):
    ada, grace, alan = people
    ada.say(ada.dm(grace)["id"], "hi")
    assert pushed_to(sent) == ["Grace"]
    assert sent[0][1]["title"] == "Ada"
    sent.clear()
    ada.say(ada.dm(grace, alan)["id"], "all of us")
    assert sorted(pushed_to(sent)) == ["Alan", "Grace"]
    titles = {e.rsplit("/", 1)[-1]: p["title"] for e, p in sent}
    assert titles == {"Grace": "Ada, Alan", "Alan": "Ada, Grace"}


def test_channel_and_here(app, people, sent):
    ada, grace, alan = people
    general = ada.channel("general")["id"]
    ada.say(general, "<!channel> standup")
    assert sorted(pushed_to(sent)) == ["Alan", "Grace"]
    sent.clear()
    ada.say(general, "<!here> anyone?")  # nobody without a socket is "here"
    assert sent == []


def test_thread_replies_reach_followers(app, people, sent):
    ada, grace, alan = people
    general = ada.channel("general")["id"]
    root = grace.say(general, "a question")
    set_user(app, alan, notify="all")
    ada.say(general, "an answer", thread_id=root["id"])
    assert pushed_to(sent) == ["Grace"]  # she started the thread; Alan doesn't follow it
    assert sent[0][1]["title"] == "Thread in #general"
    assert sent[0][1]["url"] == f"/app/c/{general}/t/{root['id']}"


def test_people_online_get_no_push(app, people, sent):
    ada, grace, alan = people
    app.extensions["broker"].touch([grace.id])
    ada.say(ada.channel("general")["id"], "<!channel> hello")
    assert pushed_to(sent) == ["Alan"]


def test_gone_subscriptions_are_forgotten(app, people, sent):
    ada, grace, _ = people
    subscribe(grace, ENDPOINT + "410")
    subscribe(grace, ENDPOINT + "500")
    ada.say(ada.dm(grace)["id"], "ping")
    assert sorted(pushed_to(sent)) == ["410", "500", "Grace"]
    with app.app_context():
        left = sorted(
            s.endpoint.rsplit("/", 1)[-1] for s in PushSubscription.query.filter_by(user_id=grace.id)
        )
    assert left == ["500", "Grace"]


def test_expired_pause_does_not_hold_back(app, people, sent):
    from datetime import timedelta

    ada, grace, _ = people
    set_user(app, grace, dnd_until=utcnow() - timedelta(minutes=1))
    ada.say(ada.dm(grace)["id"], "hello again")
    assert pushed_to(sent) == ["Grace"]
