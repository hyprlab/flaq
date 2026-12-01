"""The bot library (bots/flaqbot.py) against the server: it makes and keeps
its identity, registers its commands, answers an invocation sealed in a
message, ephemerally too, and a press on its button."""

import sys
from pathlib import Path

import pytest

from .core_support import team
from .e2e_client import FlaskTransport, Person

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "bots"))

import flaqbot  # noqa: E402


def bot_for(app, token: str, state: Path) -> flaqbot.Bot:
    bot = flaqbot.Bot("http://localhost", token, str(state))
    bot.person = Person(FlaskTransport(app.test_client(), ""), "bot")
    bot.person.call.token = token
    return bot


@pytest.fixture
def echo(app, tmp_path):
    """Ada, Grace, and an Echo bot ready to answer."""
    ada, grace = team(app)
    made = ada.ok("POST", "/api/v1/bots", {"name": "Echo"}, 201)
    bot = bot_for(app, made["token"], tmp_path / "echo.json")

    @bot.command("echo", "Say it back", text="string")
    def echo(ctx, text=""):
        ctx.reply(text)

    @bot.command("secret", "Only you")
    def secret(ctx):
        ctx.reply(
            "just you",
            ephemeral=True,
            components=[{"type": "button", "label": "Again", "custom_id": "again"}],
        )

    @bot.button("again")
    def again(ctx):
        ctx.reply("pressed")

    bot._identity()
    bot._register()
    return ada, grace, bot, made


def ask(bot_id: int, command: str, **options) -> dict:
    return {"interaction": {"type": "command", "bot_id": bot_id, "command": command, "options": options}}


def test_a_bot_answers_its_commands(app, tmp_path, echo):
    ada, grace, bot, made = echo
    assert [c["name"] for c in grace.ok("GET", "/api/v1/app-commands")["commands"]] == ["echo", "secret"]
    general = grace.channel("general")["id"]
    invocation = grace.keys.send(general, "/echo hi", more=ask(made["bot"]["id"], "echo", text="hi"))
    bot.handle(invocation)
    said = grace.history(general)["messages"]
    assert said[-1]["text"] == "hi" and said[-1]["reply_to"] == invocation["id"]
    # Again from its file: the same identity, not a new one.
    again_bot = bot_for(app, made["token"], tmp_path / "echo.json")
    again_bot._identity()
    assert again_bot.person.identity.public_key == bot.person.identity.public_key


def test_ephemeral_replies_and_presses(echo):
    ada, grace, bot, made = echo
    general = grace.channel("general")["id"]
    bot.handle(grace.keys.send(general, "/secret", more=ask(made["bot"]["id"], "secret", text="ignored")))
    mine = grace.history(general)["messages"][-1]
    assert mine["text"] == "just you" and mine["visible_to"] == grace.id
    assert ada.history(general)["messages"][-1]["text"] != "just you"
    press = {"type": "component", "bot_id": made["bot"]["id"], "custom_id": "again", "message_id": mine["id"]}
    bot.handle(grace.keys.send(general, "", more={"interaction": press}, visible_to=made["bot"]["id"]))
    assert grace.history(general)["messages"][-1]["text"] == "pressed"
