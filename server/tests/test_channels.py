"""Channels: making them, who may see them, joining and leaving, inviting
and removing, renaming, topics and archiving."""

import pytest

from . import channel_people as people
from .channel_people import general, system_texts

# The people, as fixtures.
ada, grace, alan = people.ada, people.grace, people.alan

# ————— Making channels —————


def test_a_channel_name_is_normalized_and_its_maker_owns_it(ada):
    conv = ada.channel("  #Team Updates ", purpose="  Weekly notes  ")
    assert conv["name"] == "team-updates"
    assert conv["purpose"] == "Weekly notes"
    assert conv["kind"] == "channel"
    assert conv["membership"]["role"] == "owner"
    assert conv["member_count"] == 1


@pytest.mark.parametrize("name", ["", "   ", "bad!name", "-leading", "x" * 81, 42])
def test_a_channel_name_must_follow_the_rules(ada, name):
    assert "Channel names use" in ada.refused("POST", "/channels", {"name": name})


def test_channel_names_are_unique_whatever_the_case(ada):
    ada.channel("design")
    assert "already a channel named #design" in ada.refused("POST", "/channels", {"name": "Design"}, 409)
    assert ada.refused("POST", "/channels", {"name": "general"}, 409)


def test_a_channel_can_start_with_members_without_announcing_them(ada, grace):
    conv = ada.channel("launch", member_ids=[grace.id])
    assert conv["member_count"] == 2
    assert conv["id"] in grace.mine()
    assert system_texts(ada, conv["id"]) == []


def test_bad_member_ids_create_nothing(ada):
    assert ada.refused("POST", "/channels", {"name": "oops", "member_ids": ["x"]})
    assert all(c["name"] != "oops" for c in ada.get("/channels")["channels"])


# ————— Private channels —————


def test_a_private_channel_does_not_exist_for_outsiders(ada, grace):
    secret = ada.channel("secret", private=True)
    assert secret["kind"] == "private"
    url = f"/conversations/{secret['id']}"
    for method, path in [
        ("GET", url),
        ("POST", url + "/join"),
        ("GET", url + "/members"),
        ("GET", url + "/pins"),
    ]:
        grace.refused(method, path, status=404)
    assert all(c["id"] != secret["id"] for c in grace.get("/channels")["channels"])
    assert any(c["id"] == secret["id"] for c in ada.get("/channels")["channels"])
    ada.ok("POST", url + "/members", {"user_ids": [grace.id]})
    assert grace.get(url)["conversation"]["membership"]["role"] == "member"


# ————— Joining and leaving —————


def test_anyone_can_join_and_leave_a_public_channel(ada, grace):
    conv = ada.channel("lunch")
    url = f"/conversations/{conv['id']}"
    preview = grace.get(url)["conversation"]
    assert preview["membership"] is None
    listed = next(c for c in grace.get("/channels")["channels"] if c["id"] == conv["id"])
    assert listed["member_count"] == 1 and listed["membership"] is None
    assert grace.ok("POST", url + "/join")["conversation"]["member_count"] == 2
    assert system_texts(ada, conv["id"]) == ["joined"]
    grace.ok("POST", url + "/leave")
    assert conv["id"] not in grace.mine()
    assert system_texts(ada, conv["id"]) == ["joined", "left"]


def test_the_default_channel_cannot_be_left_and_dms_cannot_be_left(ada, grace):
    assert "cannot be left" in grace.refused("POST", f"/conversations/{general(grace)['id']}/leave")
    dm = grace.ok("POST", "/dms", {"user_ids": [ada.id]})["conversation"]
    assert "closed, not left" in grace.refused("POST", f"/conversations/{dm['id']}/leave")


def test_an_archived_channel_cannot_be_joined(ada, grace):
    conv = ada.channel("old")
    ada.ok("PATCH", f"/conversations/{conv['id']}", {"archived": True})
    grace.refused("POST", f"/conversations/{conv['id']}/join", status=403)
    assert all(c["id"] != conv["id"] for c in grace.get("/channels")["channels"])
    assert any(c["id"] == conv["id"] for c in grace.get("/channels?archived=1")["channels"])


# ————— Inviting and removing —————


def test_members_invite_and_only_owners_or_admins_remove(ada, grace, alan):
    conv = grace.channel("books")
    url = f"/conversations/{conv['id']}"
    alan.refused("POST", url + "/members", {"user_ids": [ada.id]}, 403)  # not in it
    grace.refused("POST", url + "/members", {"user_ids": []})
    assert grace.ok("POST", url + "/members", {"user_ids": [alan.id]})["added"] == [alan.id]
    assert grace.ok("POST", url + "/members", {"user_ids": [alan.id]})["added"] == []
    assert alan.ok("POST", url + "/members", {"user_ids": [ada.id]})["added"] == [ada.id]
    assert "owner or an admin" in alan.refused("DELETE", f"{url}/members/{ada.id}", status=403)
    assert "Leave the channel" in alan.refused("DELETE", f"{url}/members/{alan.id}")
    grace.ok("DELETE", f"{url}/members/{alan.id}")
    assert conv["id"] not in alan.mine()
    assert "was removed" in system_texts(grace, conv["id"])
    ada.ok("DELETE", f"{url}/members/{grace.id}")  # an admin, though not the owner
    assert [m["id"] for m in ada.get(url + "/members")["members"]] == [ada.id]


def test_nobody_is_removed_from_the_default_channel(ada, grace):
    assert "Everyone is in #general" in ada.refused(
        "DELETE", f"/conversations/{general(ada)['id']}/members/{grace.id}"
    )


def test_members_list_their_roles(ada, grace):
    conv = ada.channel("roles", member_ids=[grace.id])
    roles = {m["id"]: m["role"] for m in grace.get(f"/conversations/{conv['id']}/members")["members"]}
    assert roles == {ada.id: "owner", grace.id: "member"}


# ————— Renaming, topics and archiving —————


def test_only_owners_and_admins_rename_and_it_is_announced(ada, grace, alan):
    conv = grace.channel("draft", member_ids=[alan.id])
    url = f"/conversations/{conv['id']}"
    assert "owner or an admin" in alan.refused("PATCH", url, {"name": "taken-over"}, 403)
    assert grace.ok("PATCH", url, {"name": "Final Plan"})["conversation"]["name"] == "final-plan"
    assert "renamed the channel to #final-plan" in system_texts(grace, conv["id"])
    ada.channel("busy")
    grace.refused("PATCH", url, {"name": "busy"}, 409)


def test_a_refused_request_changes_nothing(ada, grace, alan):
    conv = grace.channel("careful", member_ids=[alan.id])
    url = f"/conversations/{conv['id']}"
    alan.refused("PATCH", url, {"topic": "sneaky", "name": "renamed"}, 403)
    assert grace.get(url)["conversation"]["topic"] == ""


def test_members_set_the_topic_and_description(ada, grace):
    conv = ada.channel("plans")
    url = f"/conversations/{conv['id']}"
    grace.refused("PATCH", url, {"topic": "Not yet a member"}, 403)
    grace.ok("POST", url + "/join")
    data = grace.ok("PATCH", url, {"topic": " Ship on Friday ", "purpose": "Release planning"})[
        "conversation"
    ]
    assert (data["topic"], data["purpose"]) == ("Ship on Friday", "Release planning")
    texts = system_texts(ada, conv["id"])
    assert "set the channel topic: Ship on Friday" in texts
    assert "set the channel description: Release planning" in texts
    grace.ok("PATCH", url, {"topic": ""})
    assert system_texts(ada, conv["id"])[-1] == "cleared the channel topic"


def test_archiving_stops_posting_until_it_is_undone(ada, grace):
    conv = grace.channel("project")
    url = f"/conversations/{conv['id']}"
    grace.ok("PATCH", url, {"archived": True})
    assert grace.get(url)["conversation"]["archived"] is True
    grace.refused("POST", url + "/messages", {"text": "hello"}, 403)
    grace.refused("PATCH", url, {"topic": "too late"}, 403)
    grace.ok("PATCH", url, {"archived": False})
    grace.say(conv["id"], "back again")
    texts = system_texts(grace, conv["id"])
    assert texts[-2:] == ["archived the channel", "unarchived the channel"]


def test_the_default_channel_cannot_be_archived(ada):
    assert "cannot be archived" in ada.refused(
        "PATCH", f"/conversations/{general(ada)['id']}", {"archived": True}
    )
