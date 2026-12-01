"""Channel events are kept as data beside their English line, so each app
words them in its reader's language (system_events.py)."""

import json

import pytest
from sqlalchemy import text

from flaq import system_events
from flaq.migrations import migrate
from flaq.models import Message, db

from . import channel_people as people

ada, grace = people.ada, people.grace

EVENTS = [
    {"type": "joined"},
    {"type": "left"},
    {"type": "removed"},
    {"type": "renamed", "name": "plans"},
    {"type": "topic", "value": "Ship it: on Friday"},
    {"type": "topic", "value": ""},
    {"type": "description", "value": "Release notes"},
    {"type": "description", "value": ""},
    {"type": "archived"},
    {"type": "unarchived"},
]


@pytest.mark.parametrize("channel", [True, False])
@pytest.mark.parametrize("event", EVENTS, ids=lambda e: e["type"])
def test_an_english_line_reads_back_as_its_event(event, channel):
    assert system_events.parse(system_events.english(event, channel)) == event


def test_a_line_that_is_no_event_reads_as_none():
    assert system_events.parse("waved") is None


def events(person, conv_id):
    return [(m["event"], m["text"]) for m in person.history(conv_id) if m["kind"] == "system"]


def test_the_apps_get_each_event_and_its_english_line(ada, grace):
    conv = ada.channel("lunch", private=True)
    url = f"/conversations/{conv['id']}"
    ada.ok("POST", url + "/members", {"user_ids": [grace.id]})
    ada.ok("PATCH", url, {"name": "brunch"})
    ada.ok("PATCH", url, {"topic": "Sundays"})
    assert events(ada, conv["id"]) == [
        ({"type": "joined"}, "joined"),
        ({"type": "renamed", "name": "brunch"}, "renamed the channel to #brunch"),
        ({"type": "topic", "value": "Sundays"}, "set the channel topic: Sundays"),
    ]


def test_the_migration_fills_in_the_events_of_older_lines(app, ada):
    conv = ada.channel("old-times")
    ada.ok("PATCH", f"/conversations/{conv['id']}", {"name": "older-times"})
    with app.app_context():
        db.session.add(Message(conversation_id=conv["id"], user_id=ada.id, kind="system", text="waved"))
        db.session.commit()
        db.session.execute(text("ALTER TABLE messages DROP COLUMN event"))
        db.session.commit()
        migrate(app)
        rows = Message.query.filter_by(conversation_id=conv["id"], kind="system").order_by(Message.id).all()
        assert [(r.text, r.event and json.loads(r.event)) for r in rows] == [
            ("renamed the channel to #older-times", {"type": "renamed", "name": "older-times"}),
            ("waved", None),
        ]
