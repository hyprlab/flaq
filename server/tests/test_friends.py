"""Friends, requests and blocks, what a block closes, notes kept sealed,
and the profile fields beside the name."""

import io

from PIL import Image

from .core_support import drain, listen, team


def kinds(person) -> dict:
    return {r["user_id"]: r["type"] for r in person.ok("GET", "/api/v1/relationships")["relationships"]}


def test_a_request_accepted_is_a_friendship(app):
    ada, grace = team(app)
    inbox = listen(app, grace.id)
    assert ada.ok("POST", "/api/v1/relationships", {"handle": "@Grace"})["relationship"]["type"] == "outgoing"
    assert kinds(grace) == {ada.id: "incoming"}
    assert {"type": "relationship.changed", "user_id": ada.id, "relationship": "incoming"} in drain(inbox)
    # Asking again changes nothing; accepting makes both friends.
    ada.ok("PUT", f"/api/v1/relationships/{grace.id}", {"type": "friend"})
    assert (
        grace.ok("PUT", f"/api/v1/relationships/{ada.id}", {"type": "friend"})["relationship"]["type"]
        == "friend"
    )
    assert kinds(ada) == {grace.id: "friend"} and kinds(grace) == {ada.id: "friend"}
    ada.ok("DELETE", f"/api/v1/relationships/{grace.id}")
    assert kinds(ada) == {} and kinds(grace) == {}


def test_turning_down_and_unknown_people(app):
    ada, grace = team(app)
    ada.ok("PUT", f"/api/v1/relationships/{grace.id}", {"type": "friend"})
    grace.ok("DELETE", f"/api/v1/relationships/{ada.id}")
    assert kinds(ada) == {} and kinds(grace) == {}
    assert "No one here" in ada.refused("POST", "/api/v1/relationships", {"handle": "nobody"}, 404)
    assert "No one here" in ada.refused("POST", "/api/v1/relationships", {"handle": "ada"}, 404)
    ada.refused("PUT", f"/api/v1/relationships/{ada.id}", {"type": "friend"}, 404)
    assert (
        ada.refused("PUT", f"/api/v1/relationships/{grace.id}", {"type": "pal"})
        == "Choose friend or blocked."
    )


def test_a_block_ends_friendship_and_closes_direct_messages(app):
    ada, grace, alan = team(app, 3)
    ada.ok("PUT", f"/api/v1/relationships/{grace.id}", {"type": "friend"})
    grace.ok("PUT", f"/api/v1/relationships/{ada.id}", {"type": "friend"})
    dm = ada.dm(grace)
    ada.say(dm["id"], "hello")
    grace.ok("PUT", f"/api/v1/relationships/{ada.id}", {"type": "blocked"})
    assert kinds(grace) == {ada.id: "blocked"} and kinds(ada) == {}
    for sender in (ada, grace):
        resp = sender.call(
            "POST", f"/api/v1/conversations/{dm['id']}/messages", sender.sealed(dm["id"], "hi")
        )
        assert resp.status_code == 403 and "blocked" in resp.get_json()["error"]
    assert "can't send" in ada.refused("PUT", f"/api/v1/relationships/{grace.id}", {"type": "friend"}, 403)
    # Group messages and new direct messages: groups stay open, new ones don't.
    ada.say(ada.ok("POST", "/api/v1/dms", {"user_ids": [grace.id, alan.id]})["conversation"]["id"], "all")
    grace.ok("DELETE", f"/api/v1/relationships/{ada.id}")
    ada.say(dm["id"], "again")
    alan.ok("PUT", f"/api/v1/relationships/{ada.id}", {"type": "blocked"})
    assert "can't message" in ada.refused("POST", "/api/v1/dms", {"user_ids": [alan.id]}, 403)


def test_notes_are_kept_as_sealed_and_only_for_their_writer(app):
    ada, grace = team(app)
    inbox = listen(app, ada.id)
    ada.ok("PUT", f"/api/v1/notes/{grace.id}", {"note": "c2VhbGVk"})
    assert ada.ok("GET", "/api/v1/notes")["notes"] == {str(grace.id): "c2VhbGVk"}
    assert grace.ok("GET", "/api/v1/notes")["notes"] == {}
    assert {"type": "note.changed", "user_id": grace.id, "note": "c2VhbGVk"} in drain(inbox)
    assert ada.refused("PUT", f"/api/v1/notes/{grace.id}", {"note": "x" * 2001}) == "That note is too long."
    ada.ok("PUT", f"/api/v1/notes/{grace.id}", {"note": "bmV3"})
    assert ada.ok("GET", "/api/v1/notes")["notes"] == {str(grace.id): "bmV3"}
    ada.ok("PUT", f"/api/v1/notes/{grace.id}", {"note": ""})
    ada.ok("PUT", f"/api/v1/notes/{grace.id}", {"note": ""})
    assert ada.ok("GET", "/api/v1/notes")["notes"] == {}
    ada.refused("PUT", "/api/v1/notes/999", {"note": "x"}, 404)


def test_blocks_both_ways_and_asking_a_friend_again(app):
    ada, grace = team(app)
    ada.ok("PUT", f"/api/v1/relationships/{grace.id}", {"type": "friend"})
    grace.ok("PUT", f"/api/v1/relationships/{ada.id}", {"type": "friend"})
    assert (
        ada.ok("PUT", f"/api/v1/relationships/{grace.id}", {"type": "friend"})["relationship"]["type"]
        == "friend"
    )
    ada.ok("PUT", f"/api/v1/relationships/{grace.id}", {"type": "blocked"})
    grace.ok("PUT", f"/api/v1/relationships/{ada.id}", {"type": "blocked"})
    ada.ok("PUT", f"/api/v1/relationships/{grace.id}", {"type": "blocked"})
    assert kinds(ada) == {grace.id: "blocked"} and kinds(grace) == {ada.id: "blocked"}
    ada.ok("DELETE", f"/api/v1/relationships/{grace.id}")
    assert kinds(ada) == {} and kinds(grace) == {ada.id: "blocked"}
    ada.refused("GET", f"/api/v1/users/{grace.id}/banner", None, 404)


def test_profile_fields(app):
    ada, grace = team(app)
    ada.ok("PATCH", "/api/v1/me", {"pronouns": " she/her ", "bio": "x" * 300, "accent_color": 0x7C5CFF})
    seen = grace.ok("GET", f"/api/v1/users/{ada.id}")["user"]
    assert (seen["pronouns"], len(seen["bio"]), seen["accent_color"]) == ("she/her", 190, 0x7C5CFF)
    assert seen["joined_at"].endswith("Z") and seen["banner_url"] is None
    assert ada.refused("PATCH", "/api/v1/me", {"accent_color": "red"}) == "Choose a color."
    ada.ok("PATCH", "/api/v1/me", {"accent_color": None})
    buf = io.BytesIO()
    Image.new("RGB", (1200, 900), "violet").save(buf, "PNG")
    resp = ada.call("POST", "/api/v1/me/banner", data={"file": (io.BytesIO(buf.getvalue()), "b.png")})
    url = resp.get_json()["user"]["banner_url"]
    assert Image.open(io.BytesIO(grace.call("GET", url).data)).size == (680, 240)
    assert ada.ok("DELETE", "/api/v1/me/banner")["user"]["banner_url"] is None


def test_nicknames_and_mutual_friends(app):
    ada, grace, alan = team(app, 3)
    for a, b in ((ada, grace), (grace, ada), (ada, alan), (alan, ada), (grace, alan), (alan, grace)):
        a.ok("PUT", f"/api/v1/relationships/{b.id}", {"type": "friend"})
    assert ada.ok("GET", f"/api/v1/users/{grace.id}/mutual")["friend_ids"] == [alan.id]
    grace.ok("PUT", f"/api/v1/users/{grace.id}/nickname", {"nickname": "  Gracie "})
    seen = ada.ok("GET", f"/api/v1/users/{grace.id}")["user"]
    assert (seen["nickname"], seen["display_name"]) == ("Gracie", "Gracie")
    assert "Manage Nicknames" in grace.refused(
        "PUT", f"/api/v1/users/{alan.id}/nickname", {"nickname": "x"}, 403
    )
    ada.ok("PUT", f"/api/v1/users/{grace.id}/nickname", {"nickname": ""})
    assert ada.ok("GET", f"/api/v1/users/{grace.id}")["user"]["display_name"] == "Grace"
