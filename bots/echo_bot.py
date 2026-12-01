"""An example bot: /echo says back what it's given, /roll rolls a die, and
/poke answers only you, with a button that pokes back.

    FLAQ_SERVER=https://chat.example.com FLAQ_BOT_TOKEN=flaq_bot_... python3 bots/echo_bot.py
"""

import os
import random

from flaqbot import Bot

bot = Bot(
    os.environ["FLAQ_SERVER"], os.environ["FLAQ_BOT_TOKEN"], os.environ.get("FLAQ_BOT_STATE", "echo-bot.json")
)


@bot.command("echo", "Say it back", text="string")
def echo(ctx, text=""):
    ctx.reply(text or "(nothing)")


@bot.command("roll", "Roll a die", sides_="integer")
def roll(ctx, sides=6):
    sides = max(2, min(int(sides or 6), 1000))
    ctx.reply(f"🎲 {random.randint(1, sides)} (of {sides})", embeds=[{"title": "Dice", "color": 0x5F35F3}])


@bot.command("poke", "Poke the bot")
def poke(ctx):
    button = {"type": "button", "label": "Poke back", "style": "primary", "custom_id": "poke-back"}
    ctx.reply("You poked me. Only you can see this.", ephemeral=True, components=[button])


@bot.button("poke-back")
def poke_back(ctx):
    ctx.reply(f"<@{ctx.user_id}> poked back!")


if __name__ == "__main__":
    bot.run()
