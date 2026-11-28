"""Web Push payloads: the sealed message the service worker opens, the names
it needs for mentions, and the size push services allow (notify.py)."""

import json

from cryptography.hazmat.primitives.ciphers.aead import AESGCM

from flaq import notify

from . import test_push
from .core_support import upload
from .e2e_client import tc

# The same fixtures as test_push.py: three subscribed people, and the pushes.
sent, people = test_push.sent, test_push.people


def test_the_payload_carries_the_sealed_message_and_names(app, people, sent):
    ada, grace, alan = people
    general = ada.channel("general")["id"]
    ada.say(general, f"lunch? <@{grace.id}>")
    payload = sent[0][1]
    assert "lunch" not in json.dumps(payload)
    # What the service worker does: open the cipher with the epoch's key.
    grace.keys.load_keys(general)
    cipher = payload["cipher"]
    msgkey = tc.keys_for(grace.keys.secrets[(general, cipher["epoch"])], general, cipher["epoch"])[0]
    aad = f"flaq/msg|{general}|{cipher['epoch']}|{payload['sender_id']}|{cipher['kv']}".encode()
    opened = AESGCM(msgkey).decrypt(tc.b64d(cipher["iv"]), tc.b64d(cipher["ct"]), aad)
    assert json.loads(opened)["text"] == f"lunch? <@{grace.id}>"
    assert payload["names"] == {str(ada.id): "Ada", str(grace.id): "Grace", str(alan.id): "Alan"}


def test_a_long_message_goes_without_its_cipher(app, people, sent):
    ada, grace, _ = people
    ada.say(ada.dm(grace)["id"], "word " * 700)
    payload = sent[0][1]
    assert "cipher" not in payload and "names" not in payload
    assert payload["body"] == "Ada: New message"


def test_a_file_says_so(app, people, sent):
    ada, grace, _ = people
    ada.say(ada.dm(grace)["id"], "", files=[upload(ada)])
    assert sent[0][1]["body"] == "Ada: Shared a file"


def test_names_fit_in_the_room_left():
    members = {n: f"Person number {n:03d}" for n in range(1, 400)}
    names = notify.names_for(members, 7, {300, 5}, 500)
    assert list(names)[:3] == ["7", "5", "300"]  # the author, then who is mentioned
    assert len(json.dumps(names)) <= 500 < len(json.dumps(notify.names_for(members, 7, set(), 10_000)))


def test_a_full_payload_stays_under_the_limit(app, people, sent):
    ada, grace, alan = people
    for person in (grace, alan):
        person.ok("PATCH", "/api/v1/me", {"name": "N" * 60})
    ada.say(ada.dm(grace, alan)["id"], "x" * 1900)
    payload = json.dumps(sent[0][1])
    assert '"cipher"' in payload and len(payload) <= notify.MAX_PAYLOAD
