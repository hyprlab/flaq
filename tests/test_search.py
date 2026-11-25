"""Search: words through the blind index, the modifiers, who sees what,
and the channels and people that come with the first page."""

import io
from datetime import datetime, timedelta
from urllib.parse import urlencode

from PIL import Image

from tack.models import Message, db, utcnow

from .core_support import team, upload


def find(person, q: str, **params) -> dict:
    return person.ok("GET", "/api/v1/search?" + urlencode({"q": q, **params}))


def texts(person, q: str, **params) -> list[str]:
    return [m["text"] for m in find(person, q, **params)["messages"]]


def channel(person, name: str, private: bool = False) -> int:
    return person.ok("POST", "/api/v1/channels", {"name": name, "private": private})["conversation"]["id"]


def png() -> bytes:
    out = io.BytesIO()
    Image.new("RGB", (40, 30), (20, 120, 200)).save(out, "PNG")
    return out.getvalue()


def test_words_and_word_beginnings(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    ada.say(general, "Deploying the server tonight")
    ada.say(general, "Lunch plans?")
    assert texts(ada, "deploy") == ["Deploying the server tonight"]
    assert texts(ada, "SERV") == ["Deploying the server tonight"]
    assert texts(ada, "ploy") == []  # the middle of a word is not a match
    assert texts(ada, "lunch") == ["Lunch plans?"]
    assert texts(ada, "x") == []  # one letter asks for nothing
    assert find(ada, "")["messages"] == []


def test_every_word_must_match(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    ada.say(general, "the blue door")
    ada.say(general, "the red door")
    assert sorted(texts(ada, "door")) == ["the blue door", "the red door"]
    assert texts(ada, "blue door") == ["the blue door"]
    assert texts(ada, "blue red") == []
    assert texts(ada, "door -red") == ["the blue door"]


def test_accents_and_case_fold(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    ada.say(general, "Café crème at the Straße")
    assert texts(ada, "cafe CREME") == ["Café crème at the Straße"]
    assert texts(ada, "CAFÉ") == ["Café crème at the Straße"]
    assert texts(ada, "strasse") == ["Café crème at the Straße"]


def test_from(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    ada.say(general, "report from ada")
    grace.say(general, "report from grace")
    assert texts(ada, "report from:@grace") == ["report from grace"]
    assert texts(ada, "report from:grace") == ["report from grace"]
    assert texts(ada, "report from:me") == ["report from ada"]
    assert texts(ada, f"report from:<@{grace.id}>") == ["report from grace"]
    assert sorted(texts(ada, "report from:@ada from:@grace")) == ["report from ada", "report from grace"]
    assert texts(ada, "report from:@nobody") == []
    # A modifier alone lists everything it allows.
    assert texts(ada, "from:@grace") == ["report from grace"]


def test_in(app):
    ada, grace, alan = team(app, 3)
    general, random = ada.channel("general")["id"], ada.channel("random")["id"]
    dm = ada.dm(grace)["id"]
    group = ada.dm(grace, alan)["id"]
    for conv, where in ((general, "general"), (random, "random"), (dm, "dm"), (group, "group")):
        ada.say(conv, f"notes in {where}")
    assert texts(ada, "notes in:#random") == ["notes in random"]
    assert texts(ada, "notes in:random") == ["notes in random"]
    assert texts(ada, "notes in:#RANDOM") == ["notes in random"]
    assert texts(ada, "notes in:@grace") == ["notes in dm"]
    assert texts(grace, "notes in:@ada") == ["notes in dm"]
    assert texts(ada, "notes in:@grace,@alan") == ["notes in group"]
    assert sorted(texts(ada, "notes in:#general in:#random")) == ["notes in general", "notes in random"]
    assert texts(ada, "notes in:#nowhere") == []


def test_has(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    doc = upload(ada, "budget.xlsx")
    picture = upload(ada, "photo.png", png())
    ada.say(general, "plan with a file", file_ids=[doc["id"]])
    ada.say(general, "plan with a picture", file_ids=[picture["id"]])
    ada.say(general, "plan with a link https://example.com/plan")
    pinned = ada.say(general, "plan to pin")
    ada.ok("POST", f"/api/v1/messages/{pinned['id']}/pin")
    assert sorted(texts(ada, "plan has:file")) == ["plan with a file", "plan with a picture"]
    assert texts(ada, "plan has:image") == ["plan with a picture"]
    assert texts(ada, "plan has:link") == ["plan with a link https://example.com/plan"]
    assert texts(ada, "plan has:pin") == ["plan to pin"]
    assert texts(ada, "plan has:pins") == ["plan to pin"]
    assert texts(ada, "plan has:file has:image") == ["plan with a picture"]


def test_file_names_are_searchable(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    doc = upload(ada, "quarterly-forecast.pdf")
    ada.say(general, "", file_ids=[doc["id"]])
    found = find(ada, "forecast")["messages"]
    assert [m["files"][0]["name"] for m in found] == ["quarterly-forecast.pdf"]


def _backdate(app, message_id: int, when: datetime) -> None:
    with app.app_context():
        db.session.get(Message, message_id).created_at = when
        db.session.commit()


def test_dates(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    for text, day in (("memo one", 1), ("memo two", 2), ("memo three", 3)):
        _backdate(app, ada.say(general, text)["id"], datetime(2026, 3, day, 12, 0))
    assert texts(ada, "memo on:2026-03-02") == ["memo two"]
    assert texts(ada, "memo before:2026-03-02") == ["memo one"]
    assert texts(ada, "memo after:2026-03-02") == ["memo three"]
    assert texts(ada, "memo after:2026-03-01 before:2026-03-03") == ["memo two"]
    assert len(texts(ada, "memo before:not-a-date")) == 3


def test_days_are_the_searchers_own(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    # 03:00 UTC on the 2nd is still the 1st in New York.
    _backdate(app, ada.say(general, "late memo")["id"], datetime(2026, 3, 2, 3, 0))
    assert texts(ada, "memo on:2026-03-02") == ["late memo"]
    assert texts(ada, "memo on:2026-03-01", tz="America/New_York") == ["late memo"]
    assert texts(ada, "memo on:2026-03-02", tz="America/New_York") == []
    yesterday = utcnow() - timedelta(days=1)
    _backdate(app, ada.say(general, "older memo")["id"], yesterday.replace(hour=12))
    assert texts(ada, "memo on:yesterday") == ["older memo"]


def test_only_what_the_person_may_read(app):
    ada, grace, alan = team(app, 3)
    secret = channel(ada, "secret", private=True)
    open_channel = channel(ada, "open-plans")
    ada.say(secret, "launch codes secret")
    ada.say(open_channel, "launch codes public")
    ada.say(ada.dm(grace)["id"], "launch codes private")
    assert sorted(texts(ada, "launch")) == [
        "launch codes private",
        "launch codes public",
        "launch codes secret",
    ]
    # Alan is in neither the private channel nor the direct message; the
    # public channel he hasn't joined is still his to search.
    assert texts(alan, "launch") == ["launch codes public"]
    assert texts(alan, "launch in:#secret") == []
    assert texts(alan, "launch in:@grace") == []
    result = find(alan, "launch")
    assert [c["membership"] for c in result["conversations"]] == [None]
    assert texts(grace, "launch") == ["launch codes private", "launch codes public"]


def test_deleted_messages_are_gone_and_edits_reindexed(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    gone = ada.say(general, "temporary walrus")
    ada.call("DELETE", f"/api/v1/messages/{gone['id']}")
    assert texts(ada, "walrus") == []
    kept = ada.say(general, "first draft penguin")
    ada.ok("PATCH", f"/api/v1/messages/{kept['id']}", {"text": "final version albatross"})
    assert texts(ada, "penguin") == []
    assert texts(ada, "albatross") == ["final version albatross"]


def test_paging(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    for n in range(35):
        ada.say(general, f"update {n}")
    first = find(ada, "update")
    assert len(first["messages"]) == 30 and first["more"]
    assert first["messages"][0]["text"] == "update 34"  # newest first
    second = find(ada, "update", page=1)
    assert len(second["messages"]) == 5 and not second["more"]
    assert not {m["id"] for m in first["messages"]} & {m["id"] for m in second["messages"]}


def test_channels_and_people_come_with_the_first_page(app):
    ada, grace = team(app)
    channel(ada, "design-team")
    channel(ada, "hidden-design", private=True)
    result = find(grace, "design")
    assert [c["name"] for c in result["channels"]] == ["design-team"]
    assert [u["handle"] for u in find(ada, "gra")["users"]] == ["grace"]
    assert [c["name"] for c in find(ada, "design")["channels"]] == ["design-team", "hidden-design"]
    assert find(ada, "design", page=1)["channels"] == []
    assert find(ada, "design from:@ada")["channels"] == []
    # Wildcards typed are plain characters.
    assert find(ada, "%")["channels"] == [] and find(ada, "_")["users"] == []


def test_terms_say_what_was_matched(app):
    (ada,) = team(app, 1)
    assert find(ada, "Café from:@ada plans")["terms"] == ["cafe", "plans"]
