"""Polls: the server keeps their shape and votes, never their words."""

from .core_support import team


def poll_body(person, conv_id: int, **poll) -> dict:
    body = person.sealed(conv_id, "Where for lunch?")
    body["poll"] = {"answers": 3, "hours": 24, **poll}
    return body


def url(conv_id: int) -> str:
    return f"/api/v1/conversations/{conv_id}/messages"


def test_a_poll_takes_votes_until_it_ends(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    poll = ada.ok("POST", url(general), poll_body(ada, general), 201)["message"]
    assert poll["poll"]["answers"] == 3 and poll["poll"]["ended"] is False and poll["poll"]["votes"] == []
    votes = f"/api/v1/messages/{poll['id']}/votes"
    grace.ok("PUT", votes, {"answers": [1]})
    grace.ok("PUT", votes, {"answers": [2]})
    ada.ok("PUT", votes, {"answers": [2]})
    seen = ada.ok("GET", f"/api/v1/messages/{poll['id']}")["message"]["poll"]["votes"]
    assert sorted((v["user_id"], v["answer"]) for v in seen) == [(ada.id, 2), (grace.id, 2)]
    assert "one answer" in grace.refused("PUT", votes, {"answers": [0, 1]})
    assert "one of the poll" in grace.refused("PUT", votes, {"answers": [3]})
    assert "Only whoever" in grace.refused("POST", f"/api/v1/messages/{poll['id']}/poll/end", status=403)
    ada.ok("POST", f"/api/v1/messages/{poll['id']}/poll/end")
    assert "has ended" in grace.refused("PUT", votes, {"answers": [0]}, 403)


def test_what_a_poll_may_be(app):
    (ada,) = team(app, 1)
    general = ada.channel("general")["id"]
    for bad in ({"answers": 0}, {"answers": 11}, {"hours": 5}):
        ada.refused("POST", url(general), poll_body(ada, general, **bad))
    ada.refused("POST", url(general), {**ada.sealed(general, "x"), "poll": "yes"})
    multi = ada.ok("POST", url(general), poll_body(ada, general, multi=True, hours=1), 201)["message"]
    ada.ok("PUT", f"/api/v1/messages/{multi['id']}/votes", {"answers": [0, 2]})
    plain = ada.say(general, "no poll here")
    assert "no poll" in ada.refused("PUT", f"/api/v1/messages/{plain['id']}/votes", {"answers": [0]}, 404)
