"""Direct and group messages, membership settings, read positions, and the
lists across conversations (saved, threads, activity)."""

import pytest

from . import channel_people as people
from .channel_people import general, sign_up, system_texts

# The people, as fixtures.
ada, grace, alan = people.ada, people.grace, people.alan


def test_dms_have_no_name_or_archive(ada, grace):
    dm = ada.ok("POST", "/dms", {"user_ids": [grace.id]})["conversation"]
    assert "no settings" in ada.refused("PATCH", f"/conversations/{dm['id']}", {"name": "chat"})
    assert (
        ada.ok("PATCH", f"/conversations/{dm['id']}", {"topic": "Planning"})["conversation"]["topic"]
        == "Planning"
    )
    assert "set the conversation topic: Planning" in system_texts(ada, dm["id"])


# ————— Direct and group messages —————


def test_the_same_people_find_the_same_dm(ada, grace, alan):
    dm = ada.ok("POST", "/dms", {"user_ids": [grace.id]})["conversation"]
    assert dm["kind"] == "dm" and sorted(dm["member_ids"]) == sorted([ada.id, grace.id])
    assert grace.ok("POST", "/dms", {"user_ids": [ada.id]})["conversation"]["id"] == dm["id"]
    group = ada.ok("POST", "/dms", {"user_ids": [grace.id, alan.id]})["conversation"]
    assert group["kind"] == "group" and group["member_count"] == 3
    assert (
        alan.ok("POST", "/dms", {"user_ids": [grace.id, ada.id, alan.id]})["conversation"]["id"]
        == group["id"]
    )
    me = ada.ok("POST", "/dms", {"user_ids": []})["conversation"]
    assert me["kind"] == "dm" and me["member_ids"] == [ada.id]
    assert ada.ok("POST", "/dms", {"user_ids": [ada.id]})["conversation"]["id"] == me["id"]


def test_groups_hold_up_to_nine(app, ada):
    people = [sign_up(app, f"p{n}@example.com") for n in range(9)]
    ids = [p.id for p in people]
    assert ada.ok("POST", "/dms", {"user_ids": ids[:8]})["conversation"]["member_count"] == 9
    assert "up to 9 people" in ada.refused("POST", "/dms", {"user_ids": ids})


@pytest.mark.parametrize("body", [{}, {"user_ids": "2"}, {"user_ids": ["two"]}, {"user_ids": [True]}])
def test_a_dm_needs_a_list_of_people(ada, body):
    assert "Choose who to message" in ada.refused("POST", "/dms", body)


def test_a_dm_with_nobody_real_is_refused(ada):
    ada.refused("POST", "/dms", {"user_ids": [999]}, 404)


def test_a_closed_dm_comes_back_when_opened_again(ada, grace):
    dm = ada.ok("POST", "/dms", {"user_ids": [grace.id]})["conversation"]
    url = f"/conversations/{dm['id']}"
    assert (
        ada.ok("PATCH", url + "/membership", {"hidden": True})["conversation"]["membership"]["hidden"] is True
    )
    again = ada.ok("POST", "/dms", {"user_ids": [grace.id]})["conversation"]
    assert again["membership"]["hidden"] is False
    assert "new group message" in ada.refused("POST", url + "/members", {"user_ids": [grace.id]})


# ————— Membership settings and read positions —————


def test_membership_settings_are_each_persons_own(ada, grace):
    conv = general(grace)
    url = f"/conversations/{conv['id']}/membership"
    mine = grace.ok("PATCH", url, {"notify": "mentions", "muted": True, "starred": True})["conversation"][
        "membership"
    ]
    assert (mine["notify"], mine["muted"], mine["starred"]) == ("mentions", True, True)
    assert grace.ok("PATCH", url, {"notify": "loud"})["conversation"]["membership"]["notify"] == "mentions"
    theirs = general(ada)["membership"]
    assert (theirs["notify"], theirs["muted"], theirs["starred"]) == ("default", False, False)
    other = ada.channel("elsewhere", private=True)
    grace.refused("PATCH", f"/conversations/{other['id']}/membership", {"starred": True}, 404)


def test_read_positions_count_unread(ada, grace):
    conv_id = general(ada)["id"]
    first = grace.say(conv_id, "one")
    last = grace.say(conv_id, f"two <@{ada.id}>")
    counts = ada.mine()[conv_id]
    assert (counts["unread"], counts["mentions"]) == (2, 1)
    ada.ok("POST", f"/conversations/{conv_id}/read", {"message_id": last["id"]})
    assert ada.mine()[conv_id]["unread"] == 0
    ada.ok("POST", f"/conversations/{conv_id}/read", {"message_id": first["id"]})
    assert ada.mine()[conv_id]["unread"] == 1
    ada.refused("POST", f"/conversations/{conv_id}/read", {"message_id": "x"})
    ada.refused("POST", f"/conversations/{conv_id}/read", {"message_id": -1})


# ————— Saved, threads and activity —————


def test_saved_lists_what_was_saved_newest_first(ada):
    conv_id = general(ada)["id"]
    a, b = ada.say(conv_id, "keep this"), ada.say(conv_id, "and this")
    for m in (a, b):
        ada.ok("POST", f"/messages/{m['id']}/save")
    assert [i["message"]["id"] for i in ada.get("/saved")["items"]] == [b["id"], a["id"]]
    ada.ok("DELETE", f"/messages/{a['id']}/save")
    assert [i["message"]["id"] for i in ada.get("/saved")["items"]] == [b["id"]]


def test_threads_list_followed_threads_with_unread_replies(ada, grace):
    conv_id = general(ada)["id"]
    root = ada.say(conv_id, "Question for everyone")
    for n in range(4):
        grace.say(conv_id, f"answer {n}", thread_id=root["id"])
    threads = ada.get("/threads")["threads"]
    assert [t["root"]["id"] for t in threads] == [root["id"]]
    assert threads[0]["unread"] == 4
    assert [m["text"] for m in threads[0]["replies"]] == ["answer 1", "answer 2", "answer 3"]
    assert [t["root"]["id"] for t in grace.get("/threads")["threads"]] == [root["id"]]


def test_activity_shows_mentions_and_reactions_to_you(ada, grace):
    conv_id = general(ada)["id"]
    mine = ada.say(conv_id, "My update")
    grace.ok("POST", f"/messages/{mine['id']}/reactions", {"emoji": "tada"})
    grace.say(conv_id, f"Thanks <@{ada.id}>")
    items = ada.get("/activity")["items"]
    assert [i["kind"] for i in items] == ["mention", "reaction"]
    assert items[1]["user_id"] == grace.id and items[1]["message"]["id"] == mine["id"]
    assert grace.get("/activity")["items"] == []


def test_activity_leaves_out_channels_you_were_removed_from(ada, grace):
    conv = grace.channel("gone", private=True, member_ids=[ada.id])
    grace.say(conv["id"], f"hey <@{ada.id}>")
    assert len(ada.get("/activity")["items"]) == 1
    grace.ok("DELETE", f"/conversations/{conv['id']}/members/{ada.id}")
    assert ada.get("/activity")["items"] == []
