"""Bots: made with a token shown once, their slash commands, messages only
one person sees, and incoming webhooks sealed as they arrive."""

import sys
from pathlib import Path

from .core_support import drain, listen, team

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))

import flaqcrypto as tc  # noqa: E402


def hook_said(person, conv_id: int) -> dict:
    """The last message, a webhook's, opened as a member's app opens it."""
    m = person.history(conv_id)["messages"][-1]
    key = m["webhook_key"]
    assert key["for"] == person.id
    me = person.keys.identity
    return tc.open_webhook(m["webhook"]["sealed"], key, conv_id, m["id"], person.id, me.ecdh, me.kem)


def make_bot(admin, name="Helper"):
    made = admin.ok("POST", "/api/v1/bots", {"name": name}, 201)
    return made["bot"], made["token"]


class BotKeys:
    """A bot's own client: its token, and an identity it makes."""

    def __init__(self, app, token: str):
        self.client, self.token = app.test_client(), token
        self.identity = tc.Identity.generate()

    def call(self, method, url, body=None):
        return self.client.open(
            url, method=method, json=body, headers={"Authorization": f"Bearer {self.token}"}
        )


def test_a_bot_is_made_by_manage_server_and_signs_in_by_token(app):
    ada, grace = team(app)
    assert "Manage Server" in grace.refused("POST", "/api/v1/bots", {"name": "x"}, 403)
    bot, token = make_bot(ada)
    assert bot["is_bot"] is True and bot["handle"] == "helper"
    me = BotKeys(app, token).call("GET", "/api/v1/me").get_json()["user"]
    assert me["id"] == bot["id"]
    assert [b["id"] for b in grace.ok("GET", "/api/v1/bots")["bots"]] == [bot["id"]]
    fresh = ada.ok("POST", f"/api/v1/bots/{bot['id']}/token")["token"]
    assert BotKeys(app, token).call("GET", "/api/v1/me").status_code == 401
    assert BotKeys(app, fresh).call("GET", "/api/v1/me").status_code == 200
    ada.refused("POST", f"/api/v1/bots/{grace.id}/token", None, 404)


def test_commands_registered_and_offered(app):
    ada, grace = team(app)
    bot, token = make_bot(ada)
    inbox = listen(app, grace.id)
    commands = [
        {"name": "bad name!", "description": "The weather", "options": [{"name": "city", "required": True}]}
    ]
    keys = BotKeys(app, token)
    assert keys.call("PUT", "/api/v1/bots/@me/commands", {"commands": commands}).status_code == 400
    commands[0]["name"] = "weather"
    reply = keys.call("PUT", "/api/v1/bots/@me/commands", {"commands": commands}).get_json()
    assert reply["commands"][0]["options"] == [
        {"name": "city", "description": "", "type": "string", "required": True}
    ]
    assert {"type": "commands.changed"} in drain(inbox)
    assert grace.ok("GET", "/api/v1/bootstrap")["app_commands"][0]["name"] == "weather"
    assert "Only a bot" in grace.refused("PUT", "/api/v1/bots/@me/commands", {"commands": []}, 403)
    bad = [{"name": "x", "options": [{"name": "y", "type": "colour"}]}]
    assert keys.call("PUT", "/api/v1/bots/@me/commands", {"commands": bad}).status_code == 400
    ada.ok("DELETE", f"/api/v1/bots/{bot['id']}")
    assert grace.ok("GET", "/api/v1/app-commands")["commands"] == []


def test_a_message_one_person_sees(app):
    ada, grace, alan = team(app, 3)
    bot, _token = make_bot(ada)
    general = grace.channel("general")["id"]
    watching = listen(app, alan.id)
    body = grace.sealed(general, "pressed")
    body["visible_to"] = bot["id"]
    sent = grace.call("POST", f"/api/v1/conversations/{general}/messages", body)
    assert sent.status_code == 201
    msg = sent.get_json()["message"]
    assert msg["visible_to"] == bot["id"]
    assert not any(e.get("type") == "message.new" for e in drain(watching))
    assert msg["id"] not in [m["id"] for m in alan.history(general)["messages"]]
    assert msg["id"] in [m["id"] for m in grace.history(general)["messages"]]
    body = grace.sealed(general, "psst")
    body["visible_to"] = alan.id
    refused = grace.call("POST", f"/api/v1/conversations/{general}/messages", body)
    assert refused.status_code == 400 and "bot" in refused.get_json()["error"]


def test_webhooks_are_sealed_as_they_arrive_and_are_managed(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    assert "Manage Webhooks" in grace.refused("POST", f"/api/v1/conversations/{general}/webhooks", {}, 403)
    hook = ada.ok("POST", f"/api/v1/conversations/{general}/webhooks", {"name": "CI"}, 201)["webhook"]
    path = hook["url"].split("localhost", 1)[1]
    inbox = listen(app, grace.id)
    client = app.test_client()
    embed = {
        "title": "Build",
        "color": 0x10B981,
        "fields": [{"name": "Branch", "value": "main"}],
        "footer": {"text": "ok"},
    }
    assert (
        client.post(
            path, json={"content": "Deployed", "username": "Deploy bot", "embeds": [embed]}
        ).status_code
        == 204
    )
    said = hook_said(grace, general)
    assert said["content"] == "Deployed" and said["webhook"]["name"] == "Deploy bot"
    assert said["embeds"][0]["fields"] == [{"name": "Branch", "value": "main", "inline": False}]
    assert client.post(path, json={"text": "From Slack"}).status_code == 204
    assert hook_said(ada, general)["content"] == "From Slack"
    assert client.post(path, json={}).status_code == 400
    assert client.post(path.rsplit("/", 1)[0] + "/wrong", json={"text": "x"}).status_code == 404
    new = [e["message"] for e in drain(inbox) if e.get("type") == "message.new"]
    # Nothing in plain, stored or sent on, and no one's key in an event.
    assert new[0]["kind"] == "webhook" and new[0]["webhook"]["webhook"]["name"] == "Deploy bot"
    assert set(new[0]["webhook"]) == {"webhook", "sealed"} and new[0]["webhook_key"] is None
    with app.app_context():
        from flaq.models import Message

        assert not any("Deployed" in (m.event or "") + m.text for m in Message.query)
    listed = ada.ok("GET", f"/api/v1/conversations/{general}/webhooks")["webhooks"]
    assert [w["name"] for w in listed] == ["CI"]
    ada.ok("DELETE", f"/api/v1/webhooks/{hook['id']}")
    assert client.post(path, json={"text": "gone"}).status_code == 404


def test_what_bots_and_webhooks_turn_down(app, monkeypatch):
    from flaq import webhooks

    ada, grace = team(app)
    assert ada.refused("POST", "/api/v1/bots", {"name": " "}) == "Name the bot."
    _bot, token = make_bot(ada)
    many = {"commands": [{"name": f"c{n}"} for n in range(51)]}
    assert BotKeys(app, token).call("PUT", "/api/v1/bots/@me/commands", many).status_code == 400
    general = ada.channel("general")["id"]
    hook = ada.ok("POST", f"/api/v1/conversations/{general}/webhooks", {"name": ""}, 201)["webhook"]
    path = hook["url"].split("localhost", 1)[1]
    client = app.test_client()
    posted = client.post(path + "?wait=true", json={"content": "x", "embeds": ["junk", {"footer": "plain"}]})
    assert posted.get_json()["message"]["kind"] == "webhook"
    assert hook_said(grace, general)["embeds"][0]["footer"] == ""
    monkeypatch.setattr(webhooks, "PER_MINUTE", 1)
    webhooks._recent.clear()
    assert client.post(path, json={"text": "one"}).status_code == 204
    assert client.post(path, json={"text": "two"}).status_code == 429


def test_a_webhooks_message_sealed_by_a_member(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    hook = ada.ok("POST", f"/api/v1/conversations/{general}/webhooks", {"name": "CI"}, 201)["webhook"]
    posted = app.test_client().post(
        hook["url"].split("localhost", 1)[1] + "?wait=true", json={"content": "Deployed"}
    )
    msg = posted.get_json()["message"]
    body = grace.sealed(general, "Deployed")
    sealed = grace.ok(
        "POST", f"/api/v1/messages/{msg['id']}/seal", {"cipher": body["cipher"], "tokens": body["tokens"]}
    )
    assert sealed["sealed"] is True
    again = ada.ok("POST", f"/api/v1/messages/{msg['id']}/seal", {"cipher": body["cipher"], "tokens": []})
    assert again["sealed"] is False
    seen = ada.history(general)["messages"][-1]
    assert seen["sealed_by"] == grace.id and seen["webhook"] == {"webhook": {"id": hook["id"], "name": "CI"}}
    assert seen["text"] == "Deployed"  # opened from the cipher, the server's copy gone
    assert seen["webhook_key"] is None
    with app.app_context():
        from flaq.models import WebhookKey

        assert WebhookKey.query.filter_by(message_id=msg["id"]).count() == 0
    said = ada.say(general, "plain")
    assert "webhook" in ada.refused("POST", f"/api/v1/messages/{said['id']}/seal", {"cipher": body["cipher"]})


def test_previews_sealed_apart_leave_a_message_unedited(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    said = ada.say(general, "see https://example.com")
    extra = ada.sealed(general, "")
    ada.ok("PUT", f"/api/v1/messages/{said['id']}/embeds", {"cipher": extra["cipher"], "embed_file_ids": []})
    seen = grace.history(general)["messages"][-1]
    assert seen["embed_cipher"] is not None and seen["edited_at"] is None
    assert "author" in grace.refused("PUT", f"/api/v1/messages/{said['id']}/embeds", {"cipher": None}, 403)
    ada.ok("PUT", f"/api/v1/messages/{said['id']}/embeds", {"cipher": None})
    assert grace.history(general)["messages"][-1]["embed_cipher"] is None


def test_a_plain_webhook_message_from_before_is_sealed_the_same_way(app):
    import json

    from flaq.models import Message, db

    ada, grace = team(app)
    general = ada.channel("general")["id"]
    with app.app_context():
        said = {"webhook": {"id": 1, "name": "Old"}, "content": "Kept plain", "embeds": []}
        msg = Message(conversation_id=general, kind="webhook", text="Kept plain", event=json.dumps(said))
        db.session.add(msg)
        db.session.commit()
        msg_id = msg.id
    seen = grace.history(general)["messages"][-1]
    assert seen["webhook"]["content"] == "Kept plain" and seen["webhook_key"] is None
    body = grace.sealed(general, "Kept plain")
    grace.ok("POST", f"/api/v1/messages/{msg_id}/seal", {"cipher": body["cipher"], "tokens": body["tokens"]})
    with app.app_context():
        kept = db.session.get(Message, msg_id)
        assert kept.text == "" and json.loads(kept.event) == {"webhook": {"id": 1, "name": "Old"}}


def test_plain_webhook_messages_from_before_are_sealed_on_upgrade(app):
    """Kept in plain by 1.0.0-beta.5 and earlier: sealed for the members, or
    forgotten if deleted, and nothing left to read without a member's key."""
    import json

    from flaq.migrations import migrate
    from flaq.models import Message, Setting, db, utcnow

    ada, grace = team(app)
    general = ada.channel("general")["id"]
    with app.app_context():
        said = {"webhook": {"id": 1, "name": "Old"}, "content": "Kept plain", "embeds": []}
        rows = [
            Message(conversation_id=general, kind="webhook", text="Kept", event=json.dumps(said)),
            Message(conversation_id=general, kind="webhook", text="Deleted plain", event=json.dumps(said)),
            Message(conversation_id=general, kind="webhook", text="Before events"),
        ]
        rows[1].deleted_at = utcnow()
        db.session.add_all(rows)
        db.session.delete(db.session.get(Setting, "plain_webhooks_sealed"))
        db.session.commit()
        ids = [m.id for m in rows]
        migrate(app)
        assert db.session.get(Setting, "plain_webhooks_sealed").value == "1"
        left = " ".join((m.event or "") + m.text for m in Message.query)
        assert not any(w in left for w in ("Kept", "Deleted plain", "Before events"))
        assert json.loads(db.session.get(Message, ids[1]).event) == {"webhook": {"id": 1, "name": "Old"}}
    opened = {m["id"]: m for m in grace.history(general)["messages"]}
    me = grace.keys.identity
    for msg_id, words in ((ids[0], "Kept plain"), (ids[2], "Before events")):
        m = opened[msg_id]
        got = tc.open_webhook(
            m["webhook"]["sealed"], m["webhook_key"], general, msg_id, grace.id, me.ecdh, me.kem
        )
        assert got["content"] == words


def test_a_deleted_webhook_message_keeps_only_its_name(app):
    from flaq.models import Message, WebhookKey, db

    ada, grace = team(app)
    general = ada.channel("general")["id"]
    hook = ada.ok("POST", f"/api/v1/conversations/{general}/webhooks", {"name": "CI"}, 201)["webhook"]
    posted = app.test_client().post(
        hook["url"].split("localhost", 1)[1] + "?wait=true", json={"text": "Built"}
    )
    msg_id = posted.get_json()["message"]["id"]
    ada.ok("DELETE", f"/api/v1/messages/{msg_id}")
    with app.app_context():
        assert '"sealed"' not in db.session.get(Message, msg_id).event
        assert WebhookKey.query.filter_by(message_id=msg_id).count() == 0


def test_a_webhooks_pace_forgets_what_is_a_minute_old(monkeypatch):
    from flaq import webhooks

    now = [1000.0]
    monkeypatch.setattr(webhooks.time, "monotonic", lambda: now[0])
    monkeypatch.setattr(webhooks, "PER_MINUTE", 1)
    webhooks._recent.clear()
    assert not webhooks._too_fast(99) and webhooks._too_fast(99)
    now[0] += 61
    assert not webhooks._too_fast(99)
