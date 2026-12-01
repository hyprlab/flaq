# Bots and webhooks

Flaq has two ways for programs to take part in a server, as Discord does:
bots, which are members with their own keys, and incoming webhooks, which
post into a channel from a service elsewhere.

## Bots

A bot is made in the desktop app's Server settings > Integrations by someone
with Manage Server. It is a member like any other: it has a name, a picture
and roles, shows in the member list with a BOT badge, and reads only the
channels its roles let it see. Its token, shown once when it is made, is what
its program signs in with; a new token ends the old one, and removing the
bot signs it out.

Because a bot holds its own identity, encryption holds for it as for anyone:
its program makes the identity the first time it runs, keeps it in a file,
and is given each channel's keys by members' apps. The server never sees
what a bot reads or says.

### Running one

`bots/flaqbot.py` is a small library on the reference implementation
(`tools/flaqcrypto.py`) and the Python client the tests use
(`tools/flaqclient.py`). `bots/echo_bot.py` is an example:

```sh
pip install requests simple-websocket cryptography
FLAQ_SERVER=https://chat.example.com FLAQ_BOT_TOKEN=flaq_bot_... python3 bots/echo_bot.py
```

```python
from flaqbot import Bot

bot = Bot("https://chat.example.com", token, "mybot.json")


@bot.command("roll", "Roll a die", sides_="integer")  # a name ending in _ is optional
def roll(ctx, sides=6):
    ctx.reply(f"You rolled {random.randint(1, int(sides))}")


@bot.command("poke", "Poke the bot")
def poke(ctx):
    button = {"type": "button", "label": "Poke back", "style": "primary", "custom_id": "poke-back"}
    ctx.reply("Only you can see this.", ephemeral=True, components=[button])


@bot.button("poke-back")
def poke_back(ctx):
    ctx.reply(f"<@{ctx.user_id}> poked back!")


bot.run()
```

`bot.run()` signs in, registers the commands, and answers until stopped,
reconnecting when the connection drops. The state file holds the bot's
private keys, sealed under a key kept beside them: keep it as private as the
token.

### Slash commands

A bot registers its commands with `PUT /api/v1/bots/@me/commands`; their
names, descriptions and options are seen by the server, like a channel's
name. The apps offer them after `/` in the composer. Sending one seals an
`interaction` in the message (`{"type": "command", "bot_id", "command",
"options"}`), which the bot reads like any member and answers with a reply.

A reply can be **ephemeral**: sent with `visible_to`, it reaches only the
person who asked, and the server keeps it from everyone else's history and
socket. It is sealed under the channel's key like any message; the server
simply doesn't hand it to anyone else.

### Embeds and buttons

A bot's message may carry `embeds` (title, description, color, fields,
footer) and `components`, buttons with a `label`, a `style` (`primary`,
`secondary`, `danger`, or `link` with a `url`) and a `custom_id`. A press on
a button sends a message seen only by the bot, sealed, with
`{"type": "component", "bot_id", "message_id", "custom_id"}`; the presser's
app shows nothing for it.

## Webhooks

A webhook is a channel's address a service posts to, made in Integrations by
someone with Manage Webhooks in that channel. It takes Discord's payload,
`{"content", "username", "embeds"}`, or Slack's, `{"text"}`:

```sh
curl -X POST https://chat.example.com/api/webhooks/7/TOKEN \
  -H 'Content-Type: application/json' -d '{"content": "Deployed", "username": "CI"}'
```

The service sends its text in plain, so the server reads it once as it
arrives and seals it at once for the channel's members, keeping nothing of
it in plain; the first member's app to open it seals it again as a message
of its own (docs/ENCRYPTION.md#webhooks). The apps show it under the name it
gives, with an APP badge, and say the server read it as it arrived. No
conversation key ever reaches the server. A webhook takes at most 30
messages a minute.

For words the server never reads at all, post through a bot instead: it
seals before sending, so the service's side is end-to-end too.
