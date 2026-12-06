"""Channel events: someone joined, left or was removed, or renamed the
channel, set its topic or description, archived or unarchived it.

The server keeps each one as data, such as {"type": "renamed", "name":
"plans"}, and the apps write the sentence in their reader's language
(docs/API.md). The English line is kept beside it, as `text`, for an app too
old to know the event.
"""

import re

# The sentence after the person's name, for each event.
ENGLISH = {
    "joined": "joined",
    "left": "left",
    "removed": "was removed",
    "renamed": "renamed the channel to #{name}",
    "archived": "archived the channel",
    "unarchived": "unarchived the channel",
    "call": "started a call",
}
NOTES = ("topic", "description")  # the two texts a channel or conversation carries


def english(event: dict, channel: bool) -> str:
    kind = event["type"]
    if kind in NOTES:
        noun = "channel" if channel else "conversation"
        value = event.get("value", "")
        return f"set the {noun} {kind}: {value}" if value else f"cleared the {noun} {kind}"
    return ENGLISH[kind].format(name=event.get("name", ""))


def parse(text: str) -> dict | None:
    """The event an English line from before events were kept says, for the
    migration that fills them in."""
    for kind, line in ENGLISH.items():
        if "{name}" in line:
            if m := re.fullmatch(re.escape(line).replace(r"\{name\}", "(.*)"), text, re.S):
                return {"type": kind, "name": m.group(1)}
        elif text == line:
            return {"type": kind}
    if m := re.fullmatch(r"set the (?:channel|conversation) (topic|description): (.*)", text, re.S):
        return {"type": m.group(1), "value": m.group(2)}
    if m := re.fullmatch(r"cleared the (?:channel|conversation) (topic|description)", text):
        return {"type": m.group(1), "value": ""}
    return None
