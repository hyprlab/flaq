"""Message text: mention tokens, code left alone, previews."""

import pytest

from tack import textparse
from tack.models import Conversation

from .core_support import team


@pytest.fixture()
def people(app):
    ada, grace = team(app)
    with app.app_context():
        yield ada, grace


@pytest.mark.parametrize(
    ("raw", "want"),
    [
        ("hi @grace", "hi <@{g}>"),
        ("(@Grace)", "(<@{g}>)"),
        ("@grace's turn", "<@{g}>'s turn"),
        ("thanks @grace...", "thanks <@{g}>..."),
        ("mail grace@example.com or a@grace", "mail grace@example.com or a@grace"),
        ("@gracey and @grace-x", "@gracey and @grace-x"),
        ("`@grace` and ``` @grace ```", "`@grace` and ``` @grace ```"),
        ("```unclosed @grace", "```unclosed <@{g}>"),
        ("`not\n@grace`", "`not\n<@{g}>`"),
        ("@channel @everyone @here @Here!", "<!channel> <!channel> <!here> <!here>!"),
        ("#general and #nope and C#sharp", "<#{general}> and #nope and C#sharp"),
        ("<@5> stays", "<@5> stays"),
        ("  \r\nedges\r\n  ", "edges"),
    ],
)
def test_normalize(people, raw, want):
    ada, grace = people
    general = Conversation.query.filter_by(name="general").first().id
    assert textparse.normalize(raw) == want.format(g=grace.id, general=general)


def test_mentioned_users_and_specials_ignore_code():
    text = "<@1> `<@2>` ```<@3> <!channel>``` <!here>"
    assert textparse.mentioned_users(text) == {1}
    assert textparse.specials(text) == {"here"}
    assert textparse.specials("<!everyone>") == {"channel"}
    assert textparse.specials("`<!everyone>`") == set()
    assert textparse.specials("plain") == set()


def test_preview():
    text = "Hi <@1> and <@2>, see <#4>. `code` ```block``` <!here>"
    assert textparse.preview(text, {1: "Ada"}) == "Hi @Ada and @someone, see #channel. code block @here"
    long = textparse.preview("word " * 100, limit=20)
    assert len(long) == 20 and long.endswith("…")
    assert textparse.preview("  many\n\n  spaces  ") == "many spaces"
