"""A Flaq client in Python, end-to-end encryption included, for the tests
and for bots (bots/flaqbot.py).

It does what the apps do (docs/ENCRYPTION.md) with the reference
implementation in tools/flaqcrypto.py: derives the sign-in secret, signs in
or up for a bearer token, makes and backs up an identity, makes epochs, seals
and opens messages, and shares keys with members who lack them. It talks to
the server through a transport, so unit tests drive Flask's test client and
browser tests and bots a live server.
"""

import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import flaqcrypto as tc  # noqa: E402

CODE_RE = re.compile(r"```[\s\S]*?```|`[^`\n]*`")


def headers(transport) -> dict:
    """The app's token once it has one; until then the page's CSRF token, for
    the setup wizard, which is the one browser form a test goes through."""
    if transport.token:
        return {"Authorization": f"Bearer {transport.token}"}
    return {"X-CSRF": transport.csrf}


class RequestsTransport:
    def __init__(self, session, base: str, csrf: str):
        self.http, self.base, self.csrf, self.token = session, base, csrf, None

    def __call__(self, method: str, path: str, body=None, files=None):
        # Flask's test client takes (stream, filename) and plain form fields;
        # requests takes (filename, stream), and (None, value) for a field.
        if files is not None:
            files = {k: (v[1], v[0]) if isinstance(v, tuple) else (None, v) for k, v in files.items()}
        kwargs = {"files": files} if files is not None else {"json": body}
        resp = self.http.request(method, self.base + path, headers=headers(self), **kwargs)
        try:
            data = resp.json()
        except ValueError:
            data = {}
        return resp.status_code, data, resp.content


class Person:
    """One signed-in person and their keys."""

    def __init__(self, transport, email: str, password: str = "password1"):
        self.call, self.email, self.password = transport, email, password
        self.id = None
        self.identity: tc.Identity | None = None
        self.version = 0
        self.secrets: dict[tuple[int, int], bytes] = {}
        self.known: dict[tuple[int, int], dict] = {}  # identities, as /keys lists them

    # ———— requests ————

    def ok(self, method: str, path: str, body=None, files=None) -> dict:
        status, data, _ = self.call(method, path, body, files)
        assert status < 400, f"{method} {path}: {status} {data}"
        return data

    def auth(self, password: str | None = None) -> tuple[str, bytes]:
        pre = self.ok("GET", f"/api/v1/auth/prelogin?email={self.email}")
        return tc.derive(password or self.password, tc.b64d(pre["salt"]), pre["iterations"])

    # ———— signing in ————

    def setup(self, name: str = "Ada", **settings) -> "Person":
        """The first account, through the setup wizard (an admin), then
        signed in from an app."""
        auth, _ = self.auth()
        body = {"username": self.email, "auth": auth, "name": name, "worker_minutes": 0, **settings}
        self.ok("POST", "/setup", body)
        return self.login()

    def register(self, name: str = "") -> "Person":
        """A new account, made from an app."""
        auth, backupk = self.auth()
        body = {"name": name or self.email.split("@")[0].title(), "email": self.email, "auth": auth}
        return self._unlock(self.ok("POST", "/api/v1/auth/register", {**body, "device": "tests"}), backupk)

    def login(self) -> "Person":
        auth, backupk = self.auth()
        body = {"email": self.email, "auth": auth, "device": "tests"}
        return self._unlock(self.ok("POST", "/api/v1/auth/token", body), backupk)

    def _unlock(self, data: dict, backupk: bytes) -> "Person":
        """Signed in: the app's token from now on, then its keys."""
        self.call.token = data["token"]
        self.id, identity = data["user"]["id"], data["identity"]
        if identity["key_backup"]:
            self.identity = tc.Identity.from_backup(identity["key_backup"], backupk, self.id)
            self.version = identity["keys_version"]
        else:
            self.identity = tc.Identity.generate()
            i = self.identity
            body = {"public_key": i.public_key, "signing_key": i.signing_key, "kem_key": i.kem_key}
            body.update(kem_sig=i.kem_sig, key_backup=i.backup(backupk, self.id))
            self.version = self.ok("PUT", "/api/v1/keys/identity", body)["keys_version"]
        self.secrets.clear()
        return self

    # ———— keys ————

    def user(self, user_id: int) -> dict:
        return self.ok("GET", f"/api/v1/users/{user_id}")["user"]

    def identity_of(self, user_id: int, version: int) -> dict:
        """Identity `version` of a person; an ML-KEM key it didn't sign is dropped."""
        if (user_id, version) not in self.known:
            for k in self.ok("GET", f"/api/v1/users/{user_id}/keys")["keys"]:
                try:
                    k.get("kem_key") and tc.check_kem(k["signing_key"], k["kem_key"], k["kem_sig"])
                except tc.Refused:
                    k["kem_key"] = None
                self.known[(user_id, k["version"])] = k
        return self.known[(user_id, version)]

    def signing_key(self, user_id: int, version: int) -> str:
        return self.identity_of(user_id, version)["signing_key"]

    def _open(self, conv_id: int, epoch: int, env: dict) -> bytes:
        signer = self.signing_key(env["by"], env["kv"])
        return tc.unwrap(env, conv_id, epoch, self.id, self.version, self.identity, signer)

    def load_keys(self, conv_id: int) -> dict:
        info = self.ok("GET", f"/api/v1/conversations/{conv_id}/keys")
        for k in info["keys"]:
            if (conv_id, k["epoch"]) not in self.secrets:
                self.secrets[(conv_id, k["epoch"])] = self._open(conv_id, k["epoch"], k["envelope"])
        return info

    def _wrap(self, secret: bytes, conv_id: int, epoch: int, user_id: int, version: int) -> dict:
        k, me = self.identity_of(user_id, version), (self.identity, self.id, self.version)
        return tc.wrap(secret, conv_id, epoch, user_id, version, k["public_key"], *me, k["kem_key"])

    def rotate(self, conv_id: int, info: dict) -> int:
        epoch, secret = info["current_epoch"] + 1, tc.new_secret()
        envelopes = {
            str(r["user_id"]): self._wrap(secret, conv_id, epoch, r["user_id"], r["keys_version"])
            for r in info["recipients"]
        }
        self.ok("POST", f"/api/v1/conversations/{conv_id}/epochs", {"epoch": epoch, "envelopes": envelopes})
        self.secrets[(conv_id, epoch)] = secret
        return epoch

    def send_key(self, conv_id: int) -> tuple[int, bytes]:
        """The epoch to seal with, made first if the conversation needs one."""
        info = self.load_keys(conv_id)
        epoch = info["current_epoch"]
        if epoch == 0 or info["needs_rotation"] or info["classic"] or (conv_id, epoch) not in self.secrets:
            epoch = self.rotate(conv_id, info)
        return epoch, self.secrets[(conv_id, epoch)]

    def share_keys(self) -> int:
        """Answer what the server says this person's app can share."""
        envelopes = []
        for r in self.ok("GET", "/api/v1/keys/requests")["requests"]:
            conv_id, epoch = r["conversation_id"], r["epoch"]
            if (conv_id, epoch) not in self.secrets:
                self.load_keys(conv_id)
            secret = self.secrets[(conv_id, epoch)]
            envelope = self._wrap(secret, conv_id, epoch, r["user_id"], r["keys_version"])
            envelopes.append(
                {"conversation_id": conv_id, "epoch": epoch, "user_id": r["user_id"], "envelope": envelope}
            )
        if envelopes:
            self.ok("POST", "/api/v1/keys/share", {"envelopes": envelopes})
        return len(envelopes)

    # ———— messages ————

    def sealed(
        self,
        conv_id: int,
        text: str,
        files=(),
        mentions=None,
        mention_all=None,
        kind: str = "text",
        fmt=None,
        more=None,
    ) -> dict:
        """The body of a sealed message. Mentions not given are read off the
        text's tokens, as outgoing.js does. `more`: further payload fields,
        such as a bot's embeds and components (docs/ENCRYPTION.md#messages)."""
        if mentions is None:
            plain = CODE_RE.sub("", text)
            mentions = sorted({int(i) for i in re.findall(r"<@(\d+)>", plain)})
            mention_all = mention_all or next((w for w in ("channel", "here") if f"<!{w}>" in plain), None)
        epoch, secret = self.send_key(conv_id)
        payload = {"text": text, "kind": kind, "files": list(files)}
        if fmt:
            payload["fmt"] = fmt  # 2: Discord's markdown (docs/ENCRYPTION.md#messages)
        payload.update(more or {})
        names = " ".join([text] + [f.get("name", "") for f in files])
        return {
            "cipher": tc.seal(payload, secret, conv_id, epoch, self.id, self.identity, self.version),
            "tokens": tc.index_tokens(names, tc.keys_for(secret, conv_id, epoch)[1]),
            "mentions": list(mentions),
            "mention_all": mention_all,
        }

    def send(self, conv_id: int, text: str, **extra) -> dict:
        sealing = {
            k: extra.pop(k) for k in ("files", "mentions", "mention_all", "kind", "fmt", "more") if k in extra
        }
        body = {**self.sealed(conv_id, text, **sealing), **extra}
        body["file_ids"] = [f["id"] for f in sealing.get("files", [])]
        return self.ok("POST", f"/api/v1/conversations/{conv_id}/messages", body)["message"]

    def edit(self, message: dict, text: str, **sealing) -> dict:
        body = self.sealed(message["conversation_id"], text, **sealing)
        return self.ok("PATCH", f"/api/v1/messages/{message['id']}", body)["message"]

    def command(self, conv_id: int, name: str, args: str = "", thread_id=None) -> dict:
        """A slash command other than /me and /shrug, which are sealed messages."""
        body = {"name": name, "args": args, "thread_id": thread_id}
        return self.ok("POST", f"/api/v1/conversations/{conv_id}/commands", body)

    def read(self, message: dict) -> dict:
        """The message's payload, opened and checked."""
        conv_id, cipher = message["conversation_id"], message["cipher"]
        if (conv_id, cipher["epoch"]) not in self.secrets:
            self.load_keys(conv_id)
        secret = self.secrets[(conv_id, cipher["epoch"])]
        # A webhook's message is signed by the member whose app sealed it.
        sender = message["user_id"] or message.get("sealed_by")
        signer = self.signing_key(sender, cipher["kv"])
        return tc.open_message(cipher, secret, conv_id, sender, signer)

    def text(self, message: dict) -> str:
        return self.read(message)["text"]

    def opened(self, data):
        """data with every message in it opened in place, as e2e-open.js does
        for the web client: text, kind, and files joined to the server's by
        id; a message whose key this person lacks gets locked=True."""
        if isinstance(data, list):
            for value in data:
                self.opened(value)
        elif isinstance(data, dict):
            if data.get("cipher") and data.get("conversation_id") and data.get("kind") != "system":
                self._open_message(data)
            for key, value in data.items():
                if key != "cipher":
                    self.opened(value)
        return data

    def _open_message(self, m: dict) -> None:
        try:
            payload = self.read(m)
        except (KeyError, AssertionError):
            m.update(text="", locked=True)
            return
        server = {f["id"]: f for f in m.get("files", [])}
        files = [{**server[f["id"]], **f} for f in payload.get("files", []) if f.get("id") in server]
        m.update(text=payload["text"], kind=payload.get("kind", "text"), files=files, locked=False)

    def history(self, conv_id: int, query: str = "limit=50") -> list[str]:
        rows = self.ok("GET", f"/api/v1/conversations/{conv_id}/messages?{query}")["messages"]
        return [m["text"] if m["kind"] == "system" else self.text(m) for m in rows]

    def search_hashes(self, query: str) -> list[list[str]]:
        """One group a word, with its hash under every epoch this person holds."""
        held = [tc.keys_for(s, c, e)[1] for (c, e), s in self.secrets.items()]
        return [[tc.query_tokens(word, key)[0] for key in held] for word in tc.words(query) if len(word) >= 2]

    def search(self, query: str, q: str = "", **extra) -> list[str]:
        body = {"q": q, "words": self.search_hashes(query), **extra}
        return [self.text(m) for m in self.ok("POST", "/api/v1/search", body)["messages"]]

    # ———— files ————

    def upload(
        self, data: bytes, name: str, mime: str = "application/octet-stream", kind: str = "file"
    ) -> dict:
        import io

        filekey = tc.new_secret()
        sealed = tc.seal_file(data, filekey)
        made = self.ok("POST", "/api/v1/files", files={"file": (io.BytesIO(sealed), "sealed"), "kind": kind})[
            "file"
        ]
        return {"id": made["id"], "key": tc.b64e(filekey), "name": name, "mime": mime, "size": len(data)}

    def download(self, entry: dict) -> bytes:
        status, _, blob = self.call("GET", f"/files/{entry['id']}")
        assert status == 200, status
        return tc.open_file(blob, tc.b64d(entry["key"]))
