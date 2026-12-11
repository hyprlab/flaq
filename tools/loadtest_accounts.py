"""The accounts tools/loadtest.py runs with, end-to-end encrypted as a real
app's are (docs/ENCRYPTION.md).

Each account signs in with the secret derived from its password (never the
password), makes its identity on its first sign-in and opens its key backup
on later ones. One of them then starts a fresh epoch of #general for the run,
with an envelope for every member who has an identity, and every account
opens its own envelope, so each one seals and opens with a key it really
received. tools/flaqcrypto.py does the cryptography.
"""

from dataclasses import dataclass

import flaqcrypto as tc
import requests
from gevent.lock import Semaphore
from gevent.pool import Pool


@dataclass
class Account:
    email: str
    token: str = ""
    id: int = 0
    identity: tc.Identity | None = None
    version: int = 0
    secret: bytes = b""

    @property
    def headers(self) -> dict:
        return {"Authorization": f"Bearer {self.token}"}


class Server:
    def __init__(self, base: str, password: str):
        self.base, self.password = base.rstrip("/"), password

    def call(self, method: str, path: str, account: Account | None = None, body=None) -> dict:
        headers = account.headers if account else {}
        resp = requests.request(method, self.base + path, json=body, headers=headers, timeout=120)
        if resp.status_code not in (200, 201):
            raise RuntimeError(f"{method} {path}: {resp.status_code} {resp.text[:200]}")
        return resp.json()

    def derive(self, email: str, password: str) -> tuple[str, bytes]:
        """(auth, backupk) at the salt and cost the server gives for email."""
        pre = requests.get(self.base + "/api/v1/auth/prelogin", params={"email": email}, timeout=60).json()
        return tc.derive(password, tc.b64d(pre["salt"]), pre["iterations"])

    def set_up(self, admin: str, password: str) -> None:
        """Run the setup wizard if this is a fresh install."""
        http = requests.Session()
        page = http.get(self.base + "/login", timeout=30)
        if "/setup" not in page.url:
            return
        csrf = page.text.split('name="csrf" content="', 1)[1].split('"', 1)[0]
        auth, _ = self.derive(admin, password)
        body = {"username": admin, "auth": auth, "name": "Load Admin", "worker_minutes": 0}
        http.post(self.base + "/setup", json=body, headers={"X-CSRF": csrf}, timeout=60).raise_for_status()

    def sign_in(self, email: str, password: str | None = None) -> Account | None:
        """A bearer token and the identity, made if this is the first sign-in."""
        auth, backupk = self.derive(email, password or self.password)
        body = {"email": email, "auth": auth, "device": "loadtest"}
        resp = requests.post(self.base + "/api/v1/auth/token", json=body, timeout=60)
        if resp.status_code != 201:
            return None
        data = resp.json()
        account = Account(email, data["token"], data["user"]["id"])
        known = data["identity"]
        if known["key_backup"]:
            account.identity = tc.Identity.from_backup(known["key_backup"], backupk, account.id)
            account.version = known["keys_version"]
            return account
        account.identity = tc.Identity.generate()
        made = self.call(
            "PUT",
            "/api/v1/keys/identity",
            account,
            {
                "public_key": account.identity.public_key,
                "signing_key": account.identity.signing_key,
                "kem_key": account.identity.kem_key,
                "kem_sig": account.identity.kem_sig,
                "key_backup": account.identity.backup(backupk, account.id),
            },
        )
        account.version = made["keys_version"]
        return account

    def create(self, admin: Account, email: str, name: str) -> None:
        auth, _ = self.derive(email, self.password)
        resp = requests.post(
            self.base + "/admin/users",
            json={"username": email, "auth": auth, "name": name},
            headers=admin.headers,
            timeout=60,
        )
        if resp.status_code not in (200, 409):
            raise RuntimeError(f"could not make {email}: {resp.status_code} {resp.text[:200]}")

    def general(self, account: Account) -> int:
        convs = self.call("GET", "/api/v1/conversations", account)["conversations"]
        return next(c["id"] for c in convs if c["name"] == "general")

    def signers(self, account: Account) -> dict[tuple[int, int], str]:
        """{(user id, keys_version): signing key} of everyone's current identity."""
        users = self.call("GET", "/api/v1/users", account)["users"]
        return {(u["id"], u["keys_version"]): u["signing_key"] for u in users if u["signing_key"]}


def accounts(server: Server, args) -> list[Account]:
    """The N accounts, signed in, making those missing."""
    admin_email, _, admin_password = args.admin.partition(":")
    server.set_up(admin_email, admin_password)
    admin, one_at_a_time = None, Semaphore()

    def one(n: int) -> Account:
        nonlocal admin
        email = f"loadtest-{n:04d}@example.com"
        account = server.sign_in(email)
        if account is None:
            with one_at_a_time:  # the admin signs in once, keys and all
                admin = admin or server.sign_in(admin_email, admin_password)
            if admin is None:
                raise SystemExit(
                    f"Could not sign in as the admin {admin_email}; pass --admin EMAIL:PASSWORD."
                )
            server.create(admin, email, f"Load Test {n}")
            account = server.sign_in(email)
        return account

    return list(Pool(args.concurrency).imap(one, range(1, args.clients + 1)))


def new_epoch(server: Server, maker: Account, conv_id: int) -> int:
    """A fresh epoch of the conversation, wrapped for every member who has an
    identity, as the first app to send in it would make."""
    info = server.call("GET", f"/api/v1/conversations/{conv_id}/keys", maker)
    public = {u["id"]: u["public_key"] for u in server.call("GET", "/api/v1/users", maker)["users"]}
    epoch, secret = info["current_epoch"] + 1, tc.new_secret()
    envelopes = {
        str(r["user_id"]): tc.wrap(
            secret,
            conv_id,
            epoch,
            r["user_id"],
            r["keys_version"],
            public[r["user_id"]],
            maker.identity,
            maker.id,
            maker.version,
        )
        for r in info["recipients"]
    }
    server.call(
        "POST", f"/api/v1/conversations/{conv_id}/epochs", maker, {"epoch": epoch, "envelopes": envelopes}
    )
    return epoch


def open_keys(server: Server, accounts_: list[Account], conv_id: int, epoch: int, signers: dict, args) -> int:
    """Each account opens its own envelope of the epoch. Returns how many could."""

    def one(account: Account) -> bool:
        info = server.call("GET", f"/api/v1/conversations/{conv_id}/keys", account)
        env = next((k["envelope"] for k in info["keys"] if k["epoch"] == epoch), None)
        if env is None:
            return False
        by = signers[(env["by"], env["kv"])]
        account.secret = tc.unwrap(env, conv_id, epoch, account.id, account.version, account.identity, by)
        return True

    return sum(Pool(args.concurrency).imap(one, accounts_))
