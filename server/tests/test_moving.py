"""Moving homes (docs/IDENTITY.md#moving-homes): a new account at this
server can take an identity from another home, and a member server follows
an account to its new home when the account's own key signs the move."""

from cryptography.hazmat.primitives.asymmetric import ec

from flaq import joining, passports
from flaq.models import User, db

from . import home_people
from .home_people import Visitor

people, visitor = home_people.people, home_people.visitor


def test_a_member_follows_an_account_to_its_new_home(app, people, visitor, monkeypatch):
    ada, _ = people
    ada.ok("POST", "/admin/homes", {"policy": "any"})
    client = app.test_client()
    first = visitor.join(client).get_json()["user"]

    moved = Visitor(name="jo", home="new.example")
    moved.sign, moved.ecdh, moved.account = visitor.sign, visitor.ecdh, visitor.account
    homes = {"home.example": visitor.home_key, "new.example": moved.home_key}
    monkeypatch.setattr(joining, "fetch_key", lambda domain: passports.spki(homes[domain].public_key()))
    assert moved.join(client).status_code == 409, "a new handle needs the account's word"

    asked = client.get("/api/v1/auth/passport").get_json()
    body = {
        "passport": moved.passport(),
        "nonce": asked["nonce"],
        "ticket": asked["ticket"],
        "proof": passports.join_proof(moved.sign, asked["server_id"], asked["nonce"]),
        "move": passports.move_proof(moved.sign, moved.account, "@jo@new.example"),
    }
    joined = client.post("/api/v1/auth/passport", json=body).get_json()
    assert joined["user"]["id"] == first["id"] and joined["user"]["home"] == "new.example"

    impostor = Visitor(name="jo", home="evil.example")
    impostor.account = visitor.account
    homes["evil.example"] = impostor.home_key
    asked = client.get("/api/v1/auth/passport").get_json()
    body |= {
        "passport": impostor.passport(),
        "nonce": asked["nonce"],
        "ticket": asked["ticket"],
        "proof": passports.join_proof(impostor.sign, asked["server_id"], asked["nonce"]),
        "move": passports.move_proof(impostor.sign, impostor.account, "@jo@evil.example"),
    }
    assert client.post("/api/v1/auth/passport", json=body).status_code == 409, "other keys"


def test_a_new_account_here_takes_an_identity_from_another_home(app, people):
    ada, grace = people
    newcomer = ec.generate_private_key(ec.SECP256R1())
    sign = passports.spki(newcomer.public_key())
    with app.app_context():
        user = db.session.get(User, grace.id)
        user.public_key = user.signing_key = user.key_backup = user.account_id = None
        user.keys_version = 0
        db.session.commit()
    keys = {
        "public_key": passports.spki(ec.generate_private_key(ec.SECP256R1()).public_key()),
        "signing_key": sign,
    }
    keys["key_backup"] = "c2VhbGVk" * 8
    handle = "@grace@chat.example"

    def moving(to: str) -> dict:
        proof = passports.move_proof(newcomer, "a" * 26, to)
        return {"moving": {"account": "a" * 26, "keys_version": 3, "proof": proof}}

    assert "did not check out" in grace.refused("PUT", "/api/v1/keys/identity", keys | moving("@x@y.z"))
    good = keys | moving(handle)
    made = grace.ok("PUT", "/api/v1/keys/identity", good)
    assert made["keys_version"] == 3
    assert grace.ok("GET", "/api/v1/me")["user"]["account"] == "a" * 26
