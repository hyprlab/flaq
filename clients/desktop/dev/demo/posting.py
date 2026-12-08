"""Posts the demo community's conversations (talk.py) in the order they
happened, sealed as the apps seal them, with their pictures, threads,
inline replies, reactions, pins and poll votes (seed.py)."""

import base64
import io
from dataclasses import dataclass
from datetime import datetime
from pathlib import Path

import requests
from community import Town
from PIL import Image
from talk import Message, Section, mentions


@dataclass
class Posted:
    id: int
    conversation_id: int
    at: datetime  # local time, as talk.txt has it
    section: Section
    message: Message


def conversation(town: Town, section: Section) -> int:
    if section.kind == "dm":
        others = [town.ids[h] for h in section.key.split(",")]
        made = town.viewer.ok("POST", "/api/v1/dms", {"user_ids": others})
        return made["conversation"]["id"]
    return town.channels[section.key]


def timeline(sections: list[Section]):
    """Every message with its section and thread root, oldest first."""
    rows = []
    for section in sections:
        for msg in section.messages:
            rows.append((msg.at, section, msg, None))
            rows += [(reply.at, section, reply, msg) for reply in msg.replies]
    return sorted(rows, key=lambda r: r[0])


def photo(assets: Path, pid: str) -> dict:
    """A picture from picsum.photos (Unsplash's), kept in assets/photos."""
    path = assets / "photos" / f"{pid}.jpg"
    if not path.exists():
        path.parent.mkdir(exist_ok=True)
        path.write_bytes(requests.get(f"https://picsum.photos/id/{pid}/1600/1067", timeout=60).content)
    data = path.read_bytes()
    image = Image.open(io.BytesIO(data))
    thumb = image.copy()
    thumb.thumbnail((400, 400))
    out = io.BytesIO()
    thumb.convert("RGB").save(out, "WEBP", quality=60)
    return {
        "data": data,
        "width": image.width,
        "height": image.height,
        "thumb": "data:image/webp;base64," + base64.b64encode(out.getvalue()).decode(),
    }


def files(town: Town, msg: Message, assets: Path) -> list[dict]:
    entries = []
    for n, pid in enumerate(filter(None, msg.opts.get("image", "").split(","))):
        pic = photo(assets, pid.strip())
        entry = town.people[msg.who].upload(pic["data"], f"IMG_{4100 + int(pid) + n}.jpg", "image/jpeg")
        entry.update(width=pic["width"], height=pic["height"], thumb=pic["thumb"])
        entries.append(entry)
    return entries


def poll(msg: Message) -> tuple[dict, dict, list]:
    """The sealed poll, what the server is told of it, and who votes for which answer."""
    question, *answers = [part.strip() for part in msg.opts["poll"].split("|")]
    labels, voters = [], []
    for answer in answers:
        label, _, who = answer.rpartition("=")
        labels.append(label.strip())
        voters.append([w for w in who.split(",") if w])
    return {"poll": {"question": question, "answers": labels}}, {"answers": len(labels), "hours": 168}, voters


class Poster:
    def __init__(self, town: Town, assets: Path):
        self.town, self.assets = town, assets
        self.ids: dict[int, int] = {}  # id(Message): its message id
        self.convs: dict[int, int] = {}  # id(Section): its conversation id
        self.posted: list[Posted] = []
        self.last: dict = {}  # the body of the message just posted

    def run(self, sections: list[Section]) -> list[Posted]:
        for section in sections:
            self.convs[id(section)] = conversation(self.town, section)
        for at, section, msg, root in timeline(sections):
            self.post(at, section, msg, root)
        return self.posted

    def body(self, conv_id: int, section: Section, msg: Message, root: Message | None) -> tuple[dict, list]:
        sender = self.town.people[msg.who]
        text = mentions(msg.text, self.town.ids, self.town.channels)
        entries = files(self.town, msg, self.assets)
        more, poll_info, voters = poll(msg) if "poll" in msg.opts else ({}, None, [])
        body = sender.sealed(conv_id, text, files=entries, fmt=2, more=more)
        body["file_ids"] = [e["id"] for e in entries]
        if poll_info:
            body["poll"] = poll_info
        if root is not None:
            body["thread_id"] = self.ids[id(root)]
        if "reply" in msg.opts:
            top = section.messages
            body["reply_to"] = self.ids[id(top[top.index(msg) - int(msg.opts["reply"])])]
        if root is None and (section.kind == "forum" or section.key == "show-and-tell"):
            title = msg.opts.get("title") or msg.text.split("\n")[0][:60]
            body["thread_name"] = sender.sealed(conv_id, title, kind="thread")["cipher"]
            tags = self.town.tags.get(conv_id, {})
            body["tag_ids"] = [tags[t] for t in msg.opts.get("tags", "").split(",") if t in tags]
        return body, voters

    def post(self, at: datetime, section: Section, msg: Message, root: Message | None) -> None:
        conv_id = self.convs[id(section)]
        sender = self.town.people[msg.who]
        body, voters = self.body(conv_id, section, msg, root)
        self.last = body
        made = sender.ok("POST", f"/api/v1/conversations/{conv_id}/messages", body)["message"]
        self.ids[id(msg)] = made["id"]
        self.posted.append(Posted(made["id"], conv_id, at, section, msg))
        self.after(made["id"], conv_id, msg, voters)

    def after(self, message_id: int, conv_id: int, msg: Message, voters: list) -> None:
        town = self.town
        if "thread_name" in self.last:  # a forum or media post: listed for a week, not three days
            town.people[msg.who].ok(
                "PATCH", f"/api/v1/messages/{message_id}/thread", {"archive_after": 10080}
            )
        if "thread" in msg.opts:
            name = town.people[msg.who].sealed(conv_id, msg.opts["thread"], kind="thread")["cipher"]
            town.people[msg.who].ok(
                "POST", f"/api/v1/messages/{message_id}/thread", {"cipher": name, "archive_after": 10080}
            )
        for emoji, who in msg.opts.get("react", []):
            for handle in who:
                town.people[handle].ok("POST", f"/api/v1/messages/{message_id}/reactions", {"emoji": emoji})
        if "pin" in msg.opts:
            town.viewer.ok("POST", f"/api/v1/messages/{message_id}/pin")
        for answer, who in enumerate(voters):
            for handle in who:
                town.people[handle].ok("PUT", f"/api/v1/messages/{message_id}/votes", {"answers": [answer]})
