"""History paging: newest, before, after, around."""

from flaq.models import Message, db

from .core_support import team


def setup_history(app, count: int):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    with app.app_context():  # quicker than count posts, and the same rows
        for n in range(count):
            db.session.add(Message(conversation_id=general, user_id=ada.id, text=f"m{n}"))
        db.session.commit()
    ids = [m["id"] for m in ada.history(general, "?limit=200")["messages"]]
    return ada, grace, general, ids


def page(person, conv_id: int, query: str) -> tuple[list[int], bool, bool]:
    data = person.history(conv_id, query)
    return [m["id"] for m in data["messages"]], data["more_before"], data["more_after"]


def test_newest_page_and_paging_back(app):
    ada, _grace, general, ids = setup_history(app, 12)
    assert page(ada, general, "?limit=5") == (ids[-5:], True, False)
    assert page(ada, general, f"?limit=5&before={ids[-5]}") == (ids[2:7], True, True)
    assert page(ada, general, f"?limit=5&before={ids[2]}") == (ids[:2], False, True)
    assert page(ada, general, "?limit=50") == (ids, False, False)


def test_paging_forward(app):
    ada, _grace, general, ids = setup_history(app, 12)
    assert page(ada, general, f"?limit=5&after={ids[0]}") == (ids[1:6], True, True)
    assert page(ada, general, f"?limit=5&after={ids[6]}") == (ids[7:12], True, False)
    assert page(ada, general, f"?limit=5&after={ids[-1]}") == ([], True, False)


def test_around_a_message(app):
    ada, _grace, general, ids = setup_history(app, 12)
    got, more_before, more_after = page(ada, general, f"?limit=5&around={ids[6]}")
    assert got == ids[4:9] and more_before and more_after
    assert page(ada, general, f"?limit=5&around={ids[1]}") == (ids[:4], False, True)
    assert page(ada, general, f"?limit=5&around={ids[2]}") == (ids[:5], False, True)  # 2 before, 2 after
    assert page(ada, general, f"?limit=5&around={ids[-2]}") == (ids[-4:], True, False)
    assert page(ada, general, f"?limit=4&around={ids[-1]}")[1:] == (True, False)
    assert len(page(ada, general, f"?limit=4&around={ids[5]}")[0]) == 4


def test_limit_is_bounded(app):
    ada, _grace, general, ids = setup_history(app, 3)
    assert page(ada, general, "?limit=-4")[0] == ids[-1:]
    assert page(ada, general, "?limit=0")[0] == ids


def test_deleted_messages_hide_unless_they_have_replies(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    kept, gone = ada.say(general, "kept"), ada.say(general, "gone")
    grace.say(general, "reply", thread_id=kept["id"])
    ada.ok("DELETE", f"/api/v1/messages/{kept['id']}")
    ada.ok("DELETE", f"/api/v1/messages/{gone['id']}")
    assert [(m["id"], m["deleted"]) for m in ada.history(general)["messages"]] == [(kept["id"], True)]


def test_who_may_read_history(app):
    ada, grace = team(app)
    ada.ok("POST", "/api/v1/channels", {"name": "public"})
    ada.ok("POST", "/api/v1/channels", {"name": "secret", "private": True})
    public, secret = ada.channel("public")["id"], ada.channel("secret")["id"]
    ada.say(public, "open")
    # Not a member yet: she sees that there is a message, but holds no key to it.
    assert [(m["text"], m["locked"]) for m in grace.history(public)["messages"]] == [("", True)]
    grace.ok("POST", f"/api/v1/conversations/{public}/join")
    ada.keys.share_keys()
    assert [m["text"] for m in grace.history(public)["messages"] if m["kind"] != "system"] == ["open"]
    grace.refused("GET", f"/api/v1/conversations/{secret}/messages", status=404)
    grace.refused("GET", "/api/v1/conversations/999/messages", status=404)
