"""Flaq bots in Python (docs/BOTS.md): a bot made in Server settings >
Integrations signs in with its token, makes its own identity the first time
and keeps it in a file, registers its slash commands, and answers them, all
end to end encrypted with the reference implementation (tools/flaqcrypto.py)
through the Python client the tests use (tools/flaqclient.py).

    bot = Bot("https://chat.example.com", token, "mybot.json")

    @bot.command("roll", "Roll a die", sides="integer")
    def roll(ctx, sides=6):
        ctx.reply(f"You rolled {random.randint(1, int(sides))}")

    bot.run()

A command's invocation is a sealed message carrying `interaction`; the bot
reads it like any member of the channel and replies to it, for everyone or
(`ephemeral=True`) only for the person who asked. A press on one of its
buttons arrives as a message only the bot sees.
"""

import json
import os
import sys
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))

import flaqcrypto as tc  # noqa: E402
import requests  # noqa: E402
import simple_websocket  # noqa: E402
from flaqclient import Person, RequestsTransport  # noqa: E402


class Context:
    """One invocation: who asked, where, the options given, and replying."""

    def __init__(self, bot: "Bot", message: dict, interaction: dict):
        self.bot, self.message, self.interaction = bot, message, interaction
        self.user_id = message["user_id"]
        self.conversation_id = message["conversation_id"]
        self.options = interaction.get("options") or {}
        # A press answers the message its button is on, which everyone sees.
        self.answers = interaction.get("message_id") or message["id"]

    def reply(self, text: str, ephemeral: bool = False, embeds=(), components=()) -> dict:
        more = {}
        if embeds:
            more["embeds"] = list(embeds)
        if components:
            more["components"] = list(components)
        extra = {"reply_to": self.answers, "fmt": 2, "more": more}
        if ephemeral:
            extra["visible_to"] = self.user_id
        return self.bot.person.send(self.conversation_id, text, **extra)


class Bot:
    def __init__(self, server: str, token: str, state_file: str):
        self.server, self.state_file = server.rstrip("/"), Path(state_file)
        transport = RequestsTransport(requests.Session(), self.server, "")
        transport.token = token
        self.person = Person(transport, "bot")
        self.commands: dict[str, tuple] = {}
        self.buttons: dict[str, callable] = {}

    # ———— setting up ————

    def command(self, name: str, description: str = "", **options):
        """A slash command; options are name="string" (or integer, boolean,
        user, channel); a name ending in "_" is optional."""

        def register(handler):
            listed = [
                {"name": n.rstrip("_"), "type": t, "required": not n.endswith("_")}
                for n, t in options.items()
            ]
            self.commands[name] = (description, listed, handler)
            return handler

        return register

    def button(self, custom_id: str):
        def register(handler):
            self.buttons[custom_id] = handler
            return handler

        return register

    def _identity(self) -> None:
        """The bot's keys: from its file, or made now and kept there. Keys
        made before ML-KEM gain an ML-KEM key, once."""
        me = self.person.ok("GET", "/api/v1/me")["user"]
        self.person.id = me["id"]
        saved = json.loads(self.state_file.read_text()) if self.state_file.exists() else {}
        if saved.get("user_id") == me["id"] and me.get("public_key"):
            identity = tc.Identity.from_backup(saved["backup"], tc.b64d(saved["key"]), me["id"])
            self.person.identity, self.person.version = identity, me["keys_version"]
            if not identity.kem_seed:
                identity.kem_seed = os.urandom(64)
                self._keep(identity, tc.b64d(saved["key"]), "/api/v1/keys/kem")
            return
        identity = tc.Identity.generate()
        made = self._keep(identity, tc.new_secret(), "/api/v1/keys/identity")
        self.person.identity, self.person.version = identity, made["keys_version"]

    def _keep(self, identity, key: bytes, route: str) -> dict:
        """Sends the keys to the server and keeps them in the bot's file."""
        backup = identity.backup(key, self.person.id)
        body = {"public_key": identity.public_key, "signing_key": identity.signing_key, "key_backup": backup}
        made = self.person.ok(
            "PUT", route, {**body, "kem_key": identity.kem_key, "kem_sig": identity.kem_sig}
        )
        self.state_file.write_text(
            json.dumps({"user_id": self.person.id, "backup": backup, "key": tc.b64e(key)})
        )
        self.state_file.chmod(0o600)
        return made

    def _register(self) -> None:
        listed = [{"name": n, "description": d, "options": o} for n, (d, o, _) in self.commands.items()]
        self.person.ok("PUT", "/api/v1/bots/@me/commands", {"commands": listed})

    # ———— running ————

    def handle(self, message: dict) -> None:
        """A new message: an invocation or a press for this bot, if it is one."""
        if message.get("user_id") == self.person.id or not message.get("cipher"):
            return
        payload = self.person.read(message)
        interaction = payload.get("interaction") or {}
        if interaction.get("bot_id") != self.person.id:
            return
        ctx = Context(self, message, interaction)
        if interaction.get("type") == "component":
            handler, known = self.buttons.get(interaction.get("custom_id")), set()
        else:
            _, listed, handler = self.commands.get(interaction.get("command"), (None, [], None))
            known = {o["name"] for o in listed}
        if handler is not None:
            handler(ctx, **{k: v for k, v in ctx.options.items() if k in known})

    def _events(self) -> None:
        url = self.server.replace("http", "ws", 1) + "/api/v1/ws?client=bot"
        ws = simple_websocket.Client.connect(
            url, headers={"Authorization": f"Bearer {self.person.call.token}"}
        )
        try:
            while True:
                event = json.loads(ws.receive())
                if event.get("type") == "message.new":
                    threading.Thread(target=self._safely, args=(event["message"],), daemon=True).start()
                elif event.get("type") == "keys.needed":
                    self.person.share_keys()
        finally:
            ws.close()

    def _safely(self, message: dict) -> None:
        try:
            self.handle(message)
        except Exception as err:  # one bad message never stops the bot
            print(f"flaqbot: {err!r}", file=sys.stderr)

    def run(self) -> None:
        self._identity()
        self._register()
        self.person.share_keys()
        while True:
            try:
                self._events()
            except (simple_websocket.ConnectionClosed, OSError) as err:
                print(f"flaqbot: connection lost ({err}); again in 5 seconds", file=sys.stderr)
                time.sleep(5)
