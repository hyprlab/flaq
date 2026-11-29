"""Accounts across servers (docs/IDENTITY.md): this server as a home, which
signs passports for its own accounts, and as a member server, which takes
accounts from other homes when its admin allows it."""

from datetime import UTC, datetime, timedelta

import pytest
from cryptography.hazmat.primitives.asymmetric import ec

from flaq import joining, passports, serverkey
from flaq.models import ApiToken, KnownHome, User, db

from .core_support import team

HOME = "home.example"


@pytest.fixture()
def people(app):
    app.config["PUBLIC_URL"] = "http://chat.example"  # https:// would send the test clients there
    return team(app, 2)


def test_accounts_get_their_id_from_their_first_signing_key(app, people):
    ada, _ = people
    me = ada.ok("GET", "/api/v1/me")["user"]
    assert me["account"] == passports.account_id(ada.keys.identity.signing_key)
    assert (me["home"], me["home_name"]) == (None, None)


def test_the_server_says_it_is_a_home_once_it_has_a_domain(app, people):
    ada, _ = people
    said = ada.client.get("/.well-known/flaq").get_json()
    with app.app_context():
        key = passports.b64e(serverkey.public_spki())
    assert said["home"] == {"domain": "chat.example", "key": key, "passports": True}
    assert said["accounts_from"] == {"policy": "local", "homes": []}
    app.config["PUBLIC_URL"] = ""
    assert ada.client.get("/.well-known/flaq").get_json()["home"] is None
    assert "no address for handles" in ada.refused("POST", "/api/v1/me/passport", {}, 409)


def test_a_passport_vouches_for_the_account_and_its_keys(app, people):
    ada, _ = people
    got = ada.ok("POST", "/api/v1/me/passport", {})
    assert got["handle"] == "@ada@chat.example"
    with app.app_context():
        body = passports.open_passport(got["passport"], passports.b64e(serverkey.public_spki()))
    assert body["keys"] == {"ecdh": ada.keys.identity.public_key, "sign": ada.keys.identity.signing_key}
    assert body["account"] == passports.account_id(ada.keys.identity.signing_key)
    ada.ok("POST", "/admin/homes", {"may_leave": False})
    assert "cannot join other servers" in ada.refused("POST", "/api/v1/me/passport", {}, 403)


def test_the_server_list_is_kept_sealed_and_whole(people):
    ada, grace = people
    assert ada.ok("GET", "/api/v1/me/servers")["servers"] is None
    ada.ok("PUT", "/api/v1/me/servers", {"servers": "c2VhbGVk"})
    assert ada.ok("GET", "/api/v1/me/servers")["servers"] == "c2VhbGVk"
    assert grace.ok("GET", "/api/v1/me/servers")["servers"] is None
    assert "could not be read" in ada.refused("PUT", "/api/v1/me/servers", {"servers": 5})


# ———— taking accounts from another home ————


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

    def join(self, client, passport=None):
        asked = client.get("/api/v1/auth/passport").get_json()
        proof = passports.join_proof(self.sign, asked["server_id"], asked["nonce"])
        body = {"passport": passport or self.passport(), "nonce": asked["nonce"], "ticket": asked["ticket"]}
        return client.post("/api/v1/auth/passport", json=body | {"proof": proof, "device": "Laptop"})


@pytest.fixture()
def visitor(monkeypatch):
    jo = Visitor()
    monkeypatch.setattr(joining, "fetch_key", lambda domain: passports.spki(jo.home_key.public_key()))
    return jo


def test_a_server_takes_only_its_own_accounts_until_its_admin_says(app, people, visitor):
    ada, _ = people
    client = app.test_client()
    resp = visitor.join(client)
    assert resp.status_code == 403 and "does not take accounts from home.example" in resp.get_json()["error"]
    ada.ok("POST", "/admin/homes", {"policy": "list", "homes": "other.example"})
    assert visitor.join(client).status_code == 403
    ada.ok("POST", "/admin/homes", {"homes": "home.example https://other.example/"})
    assert ada.ok("GET", "/.well-known/flaq")["accounts_from"]["homes"] == ["home.example", "other.example"]
    assert "not a host name" in ada.refused("POST", "/admin/homes", {"homes": "bad_host!"})
    assert visitor.join(client).status_code == 201


def test_joining_with_a_passport_makes_a_member_whose_token_ends_with_it(app, people, visitor):
    ada, _ = people
    ada.ok("POST", "/admin/homes", {"policy": "any"})
    client = app.test_client()
    joined = visitor.join(client).get_json()
    assert joined["user"]["home"] == HOME and joined["user"]["home_name"] == "jo"
    assert joined["user"]["account"] == visitor.account and joined["identity"]["key_backup"] is None
    headers = {"Authorization": f"Bearer {joined['token']}"}
    convs = client.get("/api/v1/conversations", headers=headers).get_json()["conversations"]
    assert "general" in [c["name"] for c in convs]
    people_list = ada.ok("GET", "/admin/users")["users"]
    assert "@jo@home.example" in [p["email"] for p in people_list]
    again = visitor.join(client).get_json()
    assert again["user"]["id"] == joined["user"]["id"], "the same account, not a second one"

    renewed = client.post("/api/v1/auth/renew", json={"passport": visitor.passport()}, headers=headers)
    assert renewed.status_code == 200
    with app.app_context():
        row = ApiToken.query.filter_by(token_hash=ApiToken.digest(joined["token"])).one()
        row.expires_at = datetime.now(UTC).replace(tzinfo=None) - timedelta(minutes=1)
        db.session.commit()
    assert client.get("/api/v1/me", headers=headers).status_code == 401


def test_a_passport_must_check_out_and_the_home_key_is_pinned(app, people, visitor, monkeypatch):
    ada, _ = people
    ada.ok("POST", "/admin/homes", {"policy": "any"})
    client = app.test_client()
    late = visitor.passport(now=datetime.now(UTC) - timedelta(hours=25))
    assert visitor.join(client, late).status_code == 401
    assert visitor.join(client).status_code == 201
    with app.app_context():
        assert db.session.get(KnownHome, HOME).key == passports.spki(visitor.home_key.public_key())
    impostor = Visitor()
    monkeypatch.setattr(joining, "fetch_key", lambda domain: passports.spki(impostor.home_key.public_key()))
    assert impostor.join(client).status_code == 401, "signed by another key than the pinned one"
    asked = client.get("/api/v1/auth/passport").get_json()
    wrong = passports.join_proof(visitor.sign, "another-server", asked["nonce"])
    body = {
        "passport": visitor.passport(),
        "nonce": asked["nonce"],
        "ticket": asked["ticket"],
        "proof": wrong,
    }
    assert client.post("/api/v1/auth/passport", json=body).status_code == 401


def test_keys_follow_the_rules_apps_check_them_by(app, people, visitor):
    ada, _ = people
    ada.ok("POST", "/admin/homes", {"policy": "any"})
    client = app.test_client()
    assert visitor.join(client).status_code == 201
    visitor.ecdh = ec.generate_private_key(ec.SECP256R1())
    assert visitor.join(client).status_code == 409, "the same version with other keys"
    visitor.version = 2
    assert visitor.join(client).status_code == 201, "a later identity, after a reset at the home"
    visitor.version = 1
    assert visitor.join(client).status_code == 409


def test_a_closed_server_takes_only_who_its_admin_added(app, people, visitor):
    ada, _ = people
    ada.ok("POST", "/admin/homes", {"policy": "any"})
    ada.ok("POST", "/admin/registration", {"open": False})
    client = app.test_client()
    assert visitor.join(client).status_code == 403
    added = ada.ok("POST", "/admin/users", {"handle": "@jo@home.example", "name": "Jo"})["user"]
    assert added["email"] == "@jo@home.example"
    assert "is already here" in ada.refused("POST", "/admin/users", {"handle": "@jo@home.example"}, 409)
    joined = visitor.join(client).get_json()
    assert joined["user"]["id"] == added["id"] and joined["user"]["name"] == "Jo"
    assert "Only their home" in ada.refused(
        "POST", f"/admin/users/{added['id']}/password", {"auth": "x" * 43}
    )


def test_the_migration_gives_existing_accounts_their_ids(app, people):
    from sqlalchemy import text

    from flaq.migrations import migrate

    ada, _ = people
    with app.app_context():
        for column in ("account_id", "home", "home_name", "server_list"):
            if column == "account_id":
                db.session.execute(text("DROP INDEX ix_users_account_id"))
            db.session.execute(text(f"ALTER TABLE users DROP COLUMN {column}"))
        db.session.commit()
        migrate(app)
        user = db.session.get(User, ada.id)
        assert user.account_id == passports.account_id(ada.keys.identity.signing_key)


# ———— the edges ————


def test_a_home_is_fetched_from_its_well_known_address(app, monkeypatch):
    class Answer:
        def __init__(self, said):
            self.said = said

        def json(self):
            return self.said

    asked = []

    def get(url, timeout):
        asked.append(url)
        return Answer({"home": {"domain": "home.example", "key": "KEY"}} if "home.example" in url else {})

    monkeypatch.setattr(joining.requests, "get", get)
    with app.test_request_context():
        assert joining.fetch_key("home.example") == "KEY"
        with pytest.raises(Exception, match="could not be reached"):
            joining.fetch_key("elsewhere.example")
    assert asked[0] == "https://home.example/.well-known/flaq"


def test_what_a_member_server_turns_down(app, people, visitor):
    ada, grace = people
    ada.ok("POST", "/admin/homes", {"policy": "any"})
    client = app.test_client()
    asked = client.get("/api/v1/auth/passport").get_json()
    junk = client.post("/api/v1/auth/passport", json={"passport": {"body": "!!", "sig": ""}, **asked})
    assert junk.status_code == 400 and "could not be read" in junk.get_json()["error"]
    own = Visitor(home="chat.example")
    assert "This is your home" in own.join(client).get_json()["error"]
    joined = visitor.join(client).get_json()
    renamed = Visitor()
    renamed.sign, renamed.handle, renamed.home_key = visitor.sign, "@jo2@home.example", visitor.home_key
    renamed.account = visitor.account
    assert renamed.join(client).status_code == 409, "the same account under another handle"
    ada.ok("POST", f"/admin/users/{joined['user']['id']}/active", {"active": False})
    assert visitor.join(client).status_code == 403
    headers = {"Authorization": f"Bearer {joined['token']}"}
    other = Visitor(name="kim")
    assert (
        client.post("/api/v1/auth/renew", json={"passport": other.passport()}, headers=headers).status_code
        == 401
    )


def test_renewing_needs_the_same_account(app, people, visitor, monkeypatch):
    ada, _ = people
    ada.ok("POST", "/admin/homes", {"policy": "any"})
    client = app.test_client()
    joined = visitor.join(client).get_json()
    headers = {"Authorization": f"Bearer {joined['token']}"}
    other = Visitor(name="kim")
    other.home_key = visitor.home_key
    resp = client.post("/api/v1/auth/renew", json={"passport": other.passport()}, headers=headers)
    assert resp.status_code == 403 and "another account" in resp.get_json()["error"]


def test_a_home_issues_only_for_its_own_with_keys(app, people, visitor):
    ada, _ = people
    ada.ok("POST", "/admin/homes", {"policy": "any"})
    client = app.test_client()
    joined = visitor.join(client).get_json()
    headers = {"Authorization": f"Bearer {joined['token']}"}
    resp = client.post("/api/v1/me/passport", json={}, headers=headers)
    assert resp.status_code == 403 and "home.example" in resp.get_json()["error"]
    with app.app_context():
        user = db.session.get(User, ada.id)
        user.public_key = user.account_id = None
        db.session.commit()
    assert "Set up your keys first" in ada.refused("POST", "/api/v1/me/passport", {}, 409)


def test_a_server_with_no_domain_takes_its_handles_from_its_connect_name(app, people):
    ada, _ = people
    app.config["PUBLIC_URL"] = ""
    ada.ok("POST", "/admin/connect", {"on": True, "hosts": "connect.flaq.dev", "name": "anas-place"})
    assert ada.ok("GET", "/.well-known/flaq")["home"]["domain"] == "anas-place.connect.flaq.dev"


def test_the_admin_settings_refuse_what_is_not_one(people):
    ada, _ = people
    assert "Choose which homes" in ada.refused("POST", "/admin/homes", {"policy": "some"})
    assert "Give a handle" in ada.refused("POST", "/admin/users", {"handle": "@nobody"})
