"""Rules and screening, the verification wait, onboarding's roles,
slowmode, AutoMod's mention limit, scheduled events and invites."""

from datetime import timedelta

from flaq.models import User, db, utcnow

from .core_support import drain, listen, team


def post(person, conv_id, text="hi", **extra):
    return person.call(
        "POST", f"/api/v1/conversations/{conv_id}/messages", person.sealed(conv_id, text, **extra)
    )


def test_screening_waits_for_the_rules(app):
    ada, grace = team(app)
    general = grace.channel("general")["id"]
    assert "Manage Server" in grace.refused("PUT", "/api/v1/community", {"screening": True}, 403)
    now = ada.ok("PUT", "/api/v1/community", {"rules": ["Be kind", " ", "No spam"], "screening": True})
    assert now["rules"] == ["Be kind", "No spam"]
    assert grace.ok("GET", "/api/v1/bootstrap")["community"]["screening"] is True
    assert "rules" in post(grace, general).get_json()["error"]
    assert grace.ok("POST", "/api/v1/me/rules")["user"]["rules_accepted"] is True
    assert post(grace, general).status_code == 201
    ada.say(general, "admins aren't held")


def test_the_verification_wait(app):
    ada, grace = team(app)
    ada.ok("PUT", "/api/v1/community", {"verification_minutes": 10})
    general = grace.channel("general")["id"]
    assert "You can post in" in post(grace, general).get_json()["error"]
    with app.app_context():
        db.session.get(User, grace.id).created_at = utcnow() - timedelta(minutes=11)
        db.session.commit()
    assert post(grace, general).status_code == 201


def test_onboarding_gives_the_roles_chosen(app):
    ada, grace = team(app)
    role = ada.ok("POST", "/api/v1/roles", {"name": "Gamers"})["role"]["id"]
    asked = [
        {"title": "What brings you?", "options": [{"label": "Games", "role_ids": [role, 999]}, {"label": ""}]}
    ]
    now = ada.ok(
        "PUT",
        "/api/v1/community",
        {"onboarding": asked, "welcome": {"description": "Hi", "channel_ids": [1]}},
    )
    assert now["onboarding"] == [
        {"id": 0, "title": "What brings you?", "options": [{"id": 0, "label": "Games", "role_ids": [role]}]}
    ]
    me = grace.ok("POST", "/api/v1/me/onboarding", {"option_ids": ["0.0"]})["user"]
    assert me["onboarded"] is True and me["role_ids"] == [role]


def test_slowmode(app):
    ada, grace = team(app)
    general = grace.channel("general")["id"]
    url = f"/api/v1/conversations/{general}"
    assert "Choose a slowmode" in ada.refused("PATCH", url, {"slowmode": 7})
    grace.refused("PATCH", url, {"slowmode": 10}, 403)
    assert ada.ok("PATCH", url, {"slowmode": 10})["conversation"]["slowmode"] == 10
    assert post(grace, general).status_code == 201
    second = post(grace, general)
    assert second.status_code == 429 and "Slowmode" in second.get_json()["error"]
    ada.say(general, "managers aren't held")
    ada.say(general, "twice")


def test_automod_rules_and_the_mention_limit(app):
    ada, grace, alan = team(app, 3)
    inbox = listen(app, grace.id)
    rule = ada.ok("POST", "/api/v1/automod", {"name": "Spam", "kind": "mentions", "limit": 1})["rule"]
    assert {"type": "automod.changed"} in drain(inbox)
    ada.ok("POST", "/api/v1/automod", {"name": "Words", "kind": "keyword", "words": ["Bad ", "", "worse"]})
    kinds = {r["kind"]: r for r in grace.ok("GET", "/api/v1/bootstrap")["automod"]}
    assert kinds["keyword"]["words"] == ["bad", "worse"] and kinds["keyword"]["salt"] == ""
    hidden = {"name": "Hidden", "kind": "keyword", "words": ["#" + "ab" * 16], "salt": "0f" * 16}
    made = ada.ok("POST", "/api/v1/automod", hidden)["rule"]
    assert made["words"] == hidden["words"] and made["salt"] == hidden["salt"]
    assert ada.ok("PATCH", f"/api/v1/automod/{made['id']}", {"salt": "Not hex"})["rule"]["salt"] == ""
    ada.ok("DELETE", f"/api/v1/automod/{made['id']}")
    assert "Manage Server" in grace.refused("POST", "/api/v1/automod", {"kind": "links"}, 403)
    assert ada.refused("POST", "/api/v1/automod", {"kind": "nope"}) == "Choose keywords, links or mentions."
    general = grace.channel("general")["id"]
    both = post(grace, general, f"<@{ada.id}> <@{alan.id}>", mentions=[ada.id, alan.id])
    assert both.status_code == 403 and "AutoMod" in both.get_json()["error"]
    ada.ok("PATCH", f"/api/v1/automod/{rule['id']}", {"enabled": False})
    assert post(grace, general, f"<@{ada.id}> <@{alan.id}>", mentions=[ada.id, alan.id]).status_code == 201
    ada.ok("DELETE", f"/api/v1/automod/{rule['id']}")
    assert len(ada.ok("GET", "/api/v1/automod")["rules"]) == 1


def test_scheduled_events(app):
    from flaq import scheduled

    ada, grace = team(app)
    soon = (utcnow() + timedelta(hours=1)).isoformat() + "Z"
    made = ada.ok(
        "POST", "/api/v1/events", {"title": "Game night", "starts_at": soon, "location": "Discord-like"}
    )
    event = made["event"]
    assert (event["interested"], event["me_interested"]) == (1, True)
    grace.ok("PUT", f"/api/v1/events/{event['id']}/interested")
    assert grace.ok("GET", "/api/v1/events")["events"][0]["interested"] == 2
    assert "end after" in ada.refused(
        "PATCH", f"/api/v1/events/{event['id']}", {"ends_at": soon.replace("Z", "+02:00")}
    )
    assert "Only whoever" in grace.refused("PATCH", f"/api/v1/events/{event['id']}", {"title": "x"}, 403)
    assert "passed" in ada.refused(
        "POST", "/api/v1/events", {"title": "Old", "starts_at": "2000-01-01T00:00:00Z"}
    )
    inbox = listen(app, grace.id)
    with app.app_context():
        from flaq.models import ScheduledEvent

        db.session.get(ScheduledEvent, event["id"]).starts_at = utcnow() - timedelta(minutes=1)
        db.session.commit()
        assert scheduled.start_due() == 1
    assert any(e.get("type") == "event.started" for e in drain(inbox))
    grace.ok("DELETE", f"/api/v1/events/{event['id']}/interested")
    ada.ok("DELETE", f"/api/v1/events/{event['id']}")
    assert ada.ok("GET", "/api/v1/events")["events"] == []


def test_invites_from_the_app_and_the_vanity_code(app):
    ada, grace = team(app)
    general = grace.channel("general")["id"]
    made = grace.ok("POST", "/api/v1/invites", {"days": 7, "channel_id": general})["invite"]
    assert made["channel_id"] == general
    assert [i["id"] for i in grace.ok("GET", "/api/v1/invites")["invites"]] == [made["id"]]
    mine = ada.ok("POST", "/api/v1/invites", {"days": None})["invite"]
    assert "own" in grace.refused("DELETE", f"/api/v1/invites/{mine['id']}", None, 403)
    grace.ok("DELETE", f"/api/v1/invites/{made['id']}")
    assert "Manage Server" in grace.refused("PUT", "/api/v1/invites/vanity", {"code": "club"}, 403)
    vanity = ada.ok("PUT", "/api/v1/invites/vanity", {"code": "Book-Club"})["invite"]
    assert vanity["code"] == "book-club" and vanity["vanity"] is True
    assert "letters" in ada.refused("PUT", "/api/v1/invites/vanity", {"code": "x"})
    assert ada.ok("GET", "/api/v1/invites/book-club")
    assert ada.ok("PUT", "/api/v1/invites/vanity", {"code": ""})["invite"] is None


def test_what_the_audit_log_filters_and_who_reads_it(app):
    ada, grace, alan = team(app, 3)
    ada.ok("POST", "/api/v1/roles", {"name": "One"})
    ada.ok("POST", f"/api/v1/users/{alan.id}/kick", {"reason": "x"})
    assert "View Audit Log" in grace.refused("GET", "/api/v1/audit", None, 403)
    mine = ada.ok("GET", f"/api/v1/audit?user_id={ada.id}&action=role.create")["entries"]
    assert [e["action"] for e in mine] == ["role.create"]
    newest = ada.ok("GET", "/api/v1/audit")["entries"]
    older = ada.ok("GET", f"/api/v1/audit?before={newest[0]['id']}")["entries"]
    assert older and older[0]["id"] < newest[0]["id"]


def test_events_where_and_who_may_change_them(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    soon = (utcnow() + timedelta(hours=2)).isoformat()
    later = (utcnow() + timedelta(hours=3)).isoformat()
    assert (
        ada.refused("POST", "/api/v1/events", {"title": "", "starts_at": soon}) == "Give the event a title."
    )
    assert (
        ada.refused("POST", "/api/v1/events", {"title": "x", "starts_at": "soon"}) == "Choose when it starts."
    )
    made = ada.ok(
        "POST",
        "/api/v1/events",
        {"title": "Talk", "starts_at": soon, "ends_at": later, "channel_id": general},
    )["event"]
    assert made["channel_id"] == general and made["ends_at"]
    changed = ada.ok(
        "PATCH", f"/api/v1/events/{made['id']}", {"ends_at": None, "channel_id": "x", "description": "d"}
    )
    assert (changed["event"]["ends_at"], changed["event"]["channel_id"]) == (None, None)
    assert "ends" in ada.refused("PATCH", f"/api/v1/events/{made['id']}", {"ends_at": "nope"})
    from flaq import permissions

    role = ada.ok("POST", "/api/v1/roles", {"name": "quiet", "permissions": 0})["role"]["id"]
    with app.app_context():
        from flaq.models import Role

        db.session.get(Role, permissions.everyone().id).permissions = 0
        db.session.commit()
    assert role
    assert "can't make events" in grace.refused(
        "POST", "/api/v1/events", {"title": "Mine", "starts_at": soon}, 403
    )


def test_community_odd_values_and_invite_rules(app):
    ada, grace = team(app)
    ada.ok(
        "PUT",
        "/api/v1/community",
        {"rules": "not a list", "onboarding": "nope", "welcome": {"channel_ids": "x"}},
    )
    assert ada.ok("GET", "/api/v1/community")["rules"] == []
    from flaq.models import set_setting

    with app.app_context():
        set_setting("community", "{broken")
        db.session.commit()
    assert grace.ok("GET", "/api/v1/community")["screening"] is False
    assert "Choose when" in ada.refused("POST", "/api/v1/invites", {"days": 3})
    assert ada.ok("POST", "/api/v1/invites", {"days": 1, "max_uses": 2})["invite"]["max_uses"] == 2
    first = ada.ok("PUT", "/api/v1/invites/vanity", {"code": "taken-one"})["invite"]
    assert ada.ok("PUT", "/api/v1/invites/vanity", {"code": "taken-one"})["invite"]["id"] == first["id"]
    with app.app_context():
        from flaq.models import Invite

        db.session.add(Invite(code="plain-code"))
        db.session.commit()
    assert "taken" in ada.refused("PUT", "/api/v1/invites/vanity", {"code": "plain-code"}, 409)
