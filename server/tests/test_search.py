"""Search over the blind index: the app hashes each word under every epoch
it holds and sends only the hashes and the modifiers (docs/ENCRYPTION.md#search).
These tests search as the web client does, through tests/e2e_client.py."""

from datetime import datetime, timedelta

import pytest

from flaq.models import Message, db, utcnow

MODS = ("from", "mentions", "in", "has", "pinned", "before", "after", "during", "on")


def hold_all(person) -> None:
    """Every key the person has been given, as the web client loads them at start."""
    for k in person.ok("GET", "/api/v1/keys")["keys"]:
        slot = (k["conversation_id"], k["epoch"])
        person.secrets[slot] = person._open(*slot, k["envelope"])


def body(person, typed: str, **extra) -> dict:
    """The request the app makes for what was typed: modifiers as text,
    words and left-out words as hashes, has:link as the hashes of http and www."""
    parts = typed.split()
    mods = [p for p in parts if p.partition(":")[0].lower() in MODS and p.partition(":")[2]]
    plain = [p for p in parts if p not in mods and not p.startswith("-")]
    minus = [p[1:] for p in parts if p not in mods and p.startswith("-")]
    link = person.search_hashes("http www") if "has:link" in mods else []
    return {
        "q": " ".join(mods),
        "words": person.search_hashes(" ".join(plain)),
        "exclude": person.search_hashes(" ".join(minus)),
        "link": [h for group in link for h in group],
        **extra,
    }


def find(person, typed: str, **extra) -> dict:
    hold_all(person)
    return person.ok("POST", "/api/v1/search", body(person, typed, **extra))


def texts(person, typed: str, **extra) -> list[str]:
    return [person.text(m) for m in find(person, typed, **extra)["messages"]]


def conv_id(person, name: str = "general") -> int:
    convs = person.ok("GET", "/api/v1/conversations")["conversations"]
    return next(c["id"] for c in convs if c["name"] == name)


def channel(person, name: str, private: bool = False, members=()) -> int:
    made = person.ok(
        "POST", "/api/v1/channels", {"name": name, "private": private, "member_ids": list(members)}
    )
    return made["conversation"]["id"]


def dm(person, *others) -> int:
    return person.ok("POST", "/api/v1/dms", {"user_ids": [o.id for o in others]})["conversation"]["id"]


def refused(person, data: dict) -> str:
    status, answer, _ = person.call("POST", "/api/v1/search", data)
    assert status == 400, status
    return answer["error"]


def test_words_and_word_beginnings(ada):
    gen = conv_id(ada)
    ada.send(gen, "Deploying the server tonight")
    ada.send(gen, "Lunch plans?")
    assert texts(ada, "deploy") == ["Deploying the server tonight"]
    assert texts(ada, "SERV") == ["Deploying the server tonight"]
    assert texts(ada, "ploy") == []  # the middle of a word is not a match
    assert texts(ada, "lunch") == ["Lunch plans?"]
    assert texts(ada, "x") == []  # one letter asks for nothing
    assert texts(ada, "") == []


def test_every_word_must_match_and_minus_leaves_out(ada):
    gen = conv_id(ada)
    ada.send(gen, "the blue door")
    ada.send(gen, "the red door")
    assert sorted(texts(ada, "door")) == ["the blue door", "the red door"]
    assert texts(ada, "blue door") == ["the blue door"]
    assert texts(ada, "blue red") == []
    assert texts(ada, "door -red") == ["the blue door"]
    assert texts(ada, "door -blu") == ["the red door"]  # word beginnings leave out too


def test_accents_and_case_fold(ada):
    ada.send(conv_id(ada), "Café crème at noon")
    assert texts(ada, "cafe CREME") == ["Café crème at noon"]
    assert texts(ada, "CAFÉ") == ["Café crème at noon"]


def test_from(ada, people):
    grace = people("grace@example.com", "Grace")
    gen = conv_id(ada)
    ada.send(gen, "report from ada")
    grace.send(gen, "report from grace")
    handle = ada.user(grace.id)["handle"]
    assert texts(ada, f"report from:@{handle}") == ["report from grace"]
    assert texts(ada, f"report from:{handle}") == ["report from grace"]
    assert texts(ada, "report from:me") == ["report from ada"]
    assert texts(ada, f"report from:<@{grace.id}>") == ["report from grace"]
    assert len(texts(ada, f"report from:me from:@{handle}")) == 2
    assert texts(ada, "report from:@nobody") == []
    assert texts(ada, f"from:@{handle}") == ["report from grace"]  # a modifier alone lists all it allows


def test_in(ada, people):
    grace, alan = people("grace@example.com", "Grace"), people("alan@example.com", "Alan")
    handles = ada.user(grace.id)["handle"], ada.user(alan.id)["handle"]
    places = {
        "general": conv_id(ada),
        "random": conv_id(ada, "random"),
        "dm": dm(ada, grace),
        "group": dm(ada, grace, alan),
    }
    for where, conv in places.items():
        ada.send(conv, f"notes in {where}")
    assert texts(ada, "notes in:#random") == ["notes in random"]
    assert texts(ada, "notes in:random") == ["notes in random"]
    assert texts(ada, "notes in:#RANDOM") == ["notes in random"]
    assert texts(ada, f"notes in:@{handles[0]}") == ["notes in dm"]
    assert texts(ada, f"notes in:@{handles[0]},@{handles[1]}") == ["notes in group"]
    assert sorted(texts(ada, "notes in:#general in:#random")) == ["notes in general", "notes in random"]
    assert texts(ada, "notes in:#nowhere") == []
    assert texts(grace, f"notes in:@{grace.user(ada.id)['handle']}") == ["notes in dm"]


def test_has(ada):
    gen = conv_id(ada)
    doc = ada.upload(b"some numbers", "budget.xlsx")
    picture = ada.upload(b"not really a png", "photo.png", "image/png", kind="image")
    ada.send(gen, "plan with a file", files=[doc])
    ada.send(gen, "plan with a picture", files=[picture])
    ada.send(gen, "plan with a link https://example.com/plan")
    ada.send(gen, "plan with www.example.com")
    pinned = ada.send(gen, "plan to pin")
    ada.ok("POST", f"/api/v1/messages/{pinned['id']}/pin")
    assert sorted(texts(ada, "plan has:file")) == ["plan with a file", "plan with a picture"]
    assert texts(ada, "plan has:image") == ["plan with a picture"]
    assert sorted(texts(ada, "plan has:link")) == [
        "plan with a link https://example.com/plan",
        "plan with www.example.com",
    ]
    assert texts(ada, "plan has:pin") == ["plan to pin"]
    assert texts(ada, "plan has:pins") == ["plan to pin"]
    assert texts(ada, "plan has:file has:image") == ["plan with a picture"]
    assert texts(ada, "budget") == ["plan with a file"]  # file names are in the index too


def _backdate(app, message_id: int, when: datetime) -> None:
    with app.app_context():
        db.session.get(Message, message_id).created_at = when
        db.session.commit()


def test_dates_are_the_searchers_own(app, ada):
    gen = conv_id(ada)
    for text, day in (("memo one", 1), ("memo two", 2), ("memo three", 3)):
        _backdate(app, ada.send(gen, text)["id"], datetime(2026, 3, day, 12, 0))
    assert texts(ada, "memo on:2026-03-02") == ["memo two"]
    assert texts(ada, "memo before:2026-03-02") == ["memo one"]
    assert texts(ada, "memo after:2026-03-02") == ["memo three"]
    assert texts(ada, "memo after:2026-03-01 before:2026-03-03") == ["memo two"]
    assert len(texts(ada, "memo before:not-a-date")) == 3
    # 03:00 UTC on the 4th is still the 3rd in New York.
    _backdate(app, ada.send(gen, "late memo")["id"], datetime(2026, 3, 4, 3, 0))
    assert texts(ada, "late on:2026-03-03", tz="America/New_York") == ["late memo"]
    assert texts(ada, "late on:2026-03-04", tz="America/New_York") == []
    _backdate(app, ada.send(gen, "older memo")["id"], (utcnow() - timedelta(days=1)).replace(hour=12))
    assert texts(ada, "memo on:yesterday") == ["older memo"]


def test_only_what_the_person_may_read_whatever_hashes_are_sent(ada, people):
    grace, alan = people("grace@example.com", "Grace"), people("alan@example.com", "Alan")
    secret = channel(ada, "secret", private=True, members=[grace.id])
    public = channel(ada, "open-plans")
    ada.send(secret, "launch codes secret")
    ada.send(public, "launch codes public")
    ada.send(dm(ada, grace), "launch codes private")
    assert len(texts(ada, "launch")) == 3
    assert sorted(texts(grace, "launch")) == [
        "launch codes private",
        "launch codes public",
        "launch codes secret",
    ]
    # Alan may see only the public channel, which he is in like everyone;
    # Ada's hashes, sent as his, find nothing more than his own do.
    hold_all(ada)
    stolen = body(ada, "launch")
    found = alan.ok("POST", "/api/v1/search", stolen)
    assert [m["conversation_id"] for m in found["messages"]] == [public]
    assert alan.ok("POST", "/api/v1/search", dict(stolen, q="in:#secret"))["messages"] == []
    assert texts(alan, "launch") == ["launch codes public"]
    listed = alan.ok("POST", "/api/v1/search", {"q": f"from:<@{ada.id}>"})["messages"]
    assert {m["conversation_id"] for m in listed} == {public}


def test_a_newcomer_finds_history_once_a_member_shares_keys(ada, people):
    gen = conv_id(ada)
    ada.send(gen, "the archive password policy")
    linus = people("linus@example.com", "Linus")
    assert texts(linus, "archive") == []  # no keys yet: nothing to hash under
    assert ada.share_keys() >= 1
    assert texts(linus, "archive") == ["the archive password policy"]


def test_deleted_messages_are_gone_and_edits_reindexed(ada):
    gen = conv_id(ada)
    gone = ada.send(gen, "temporary walrus")
    ada.ok("DELETE", f"/api/v1/messages/{gone['id']}")
    assert texts(ada, "walrus") == []
    kept = ada.send(gen, "first draft penguin")
    ada.edit(kept, "final version albatross")
    assert texts(ada, "penguin") == []
    assert texts(ada, "albatross") == ["final version albatross"]


def test_paging(ada):
    gen = conv_id(ada)
    for n in range(35):
        ada.send(gen, f"update {n}")
    first = find(ada, "update")
    assert len(first["messages"]) == 30 and first["more"]
    assert ada.text(first["messages"][0]) == "update 34"  # newest first
    second = find(ada, "update", page=1)
    assert len(second["messages"]) == 5 and not second["more"]
    assert not {m["id"] for m in first["messages"]} & {m["id"] for m in second["messages"]}


def test_oldest_first_and_the_total(ada):
    gen = conv_id(ada)
    for n in range(3):
        ada.send(gen, f"tally {n}")
    found = find(ada, "tally", sort="oldest")
    assert [ada.text(m) for m in found["messages"]] == ["tally 0", "tally 1", "tally 2"]
    assert found["total"] == 3


def test_mentions_pinned_and_more_kinds(ada, people):
    grace = people("grace@example.com", "Grace")
    gen = conv_id(ada)
    handle = ada.user(grace.id)["handle"]
    url = f"/api/v1/conversations/{gen}/messages"
    ada.send(gen, f"memo for <@{grace.id}>")
    ada.send(gen, "memo for no one")
    pinned = ada.send(gen, "memo pinned")
    ada.ok("POST", f"/api/v1/messages/{pinned['id']}/pin")
    clip = ada.upload(b"frames", "clip.mp4", "video/mp4", kind="video")
    ada.send(gen, "memo with a clip", files=[clip])
    preview = ada.upload(b"a page's picture", "preview.png", "image/png", kind="image")
    ada.ok("POST", url, {**ada.sealed(gen, "memo with a preview"), "embed_file_ids": [preview["id"]]})
    ada.ok("POST", url, {**ada.sealed(gen, "memo poll"), "poll": {"answers": 2, "hours": 1}})
    assert texts(ada, f"memo mentions:@{handle}") == [f"memo for <@{grace.id}>"]
    assert texts(ada, "memo pinned:true") == ["memo pinned"]
    assert "memo pinned" not in texts(ada, "memo pinned:false")
    assert texts(ada, "memo has:video") == ["memo with a clip"]
    assert texts(ada, "memo has:embed") == ["memo with a preview"]
    assert "memo with a preview" not in texts(ada, "memo has:file")
    assert texts(ada, "memo has:poll") == ["memo poll"]
    assert len(texts(ada, "memo during:today")) == 6


def test_a_word_with_no_hashes_matches_nothing(ada):
    ada.send(conv_id(ada), "anything at all")
    assert ada.ok("POST", "/api/v1/search", {"q": "from:me", "words": [[]]})["messages"] == []
    assert ada.ok("POST", "/api/v1/search", {"q": "has:link", "link": []})["messages"] == []
    assert len(ada.ok("POST", "/api/v1/search", {"q": "from:me", "exclude": [[]]})["messages"]) == 1


@pytest.mark.parametrize(
    "data",
    [
        {"words": "walrus"},
        {"words": ["0123456789abcdef"]},
        {"words": [["walrus"]]},
        {"words": [["0123456789ABCDEF"]]},
        {"exclude": [[1]]},
        {"link": "http"},
        {"words": [["0" * 16]] * 11},
        {"words": [[f"{n:016x}" for n in range(5001)]]},
        {"words": [[f"{n:016x}" for n in range(5000)]] * 7},
    ],
)
def test_malformed_searches_are_refused(ada, data):
    assert refused(ada, data)


def test_words_sent_as_text_are_not_read(ada):
    """The server reads only modifiers from q; a word there is ignored, not searched."""
    ada.send(conv_id(ada), "the zeppelin lands")
    assert ada.ok("POST", "/api/v1/search", {"q": "zeppelin"})["messages"] == []
    assert len(ada.ok("POST", "/api/v1/search", {"q": "zeppelin from:me"})["messages"]) == 1
