"""What the tests of accounts across servers share (test_homes.py,
test_moving.py): a server with a domain and two people on it, and an account
from another home with that home's key."""

import pytest
from cryptography.hazmat.primitives.asymmetric import ec

from flaq import joining, passports

from .core_support import team

HOME = "home.example"


@pytest.fixture()
def people(app):
    app.config["PUBLIC_URL"] = "http://chat.example"  # https:// would send the test clients there
    return team(app, 2)


class Visitor:
    """An account at another home: its keys, and the home's key."""

    def __init__(self, name="jo", home=HOME):
        self.home_key = ec.generate_private_key(ec.SECP256R1())
        self.sign, self.ecdh = (
            ec.generate_private_key(ec.SECP256R1()),
            ec.generate_private_key(ec.SECP256R1()),
        )
        self.handle, self.version = f"@{name}@{home}", 1
        self.account = passports.account_id(passports.spki(self.sign.public_key()))

    def passport(self, **kw):
        keys = {
            "ecdh": passports.spki(self.ecdh.public_key()),
            "sign": passports.spki(self.sign.public_key()),
        }
        return passports.issue(self.home_key, self.handle, self.account, keys, self.version, **kw)

    def join(self, client, passport=None, **extra):
        asked = client.get("/api/v1/auth/passport").get_json()
        proof = passports.join_proof(self.sign, asked["server_id"], asked["nonce"])
        body = {"passport": passport or self.passport(), "nonce": asked["nonce"], "ticket": asked["ticket"]}
        return client.post("/api/v1/auth/passport", json=body | {"proof": proof, "device": "Laptop"} | extra)


@pytest.fixture()
def visitor(monkeypatch):
    jo = Visitor()
    monkeypatch.setattr(joining, "fetch_key", lambda domain: passports.spki(jo.home_key.public_key()))
    return jo
