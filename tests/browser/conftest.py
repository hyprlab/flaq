"""Browser test fixtures.

Every test gets its own server (gunicorn, as in production, see serve.py) on
a free port with an empty data directory, so tests share nothing. Data is
arranged over HTTP with `Api`, the way the client itself talks to the server;
the browser is only used for what a person would do.

A page fails its test if any uncaught JavaScript error happens on it.
"""

import re
import socket
import subprocess
import sys
import time
from pathlib import Path

import pytest
import requests

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
import flaqcrypto as tc  # noqa: E402

from .serve import GOOD_TOKEN

playwright_api = pytest.importorskip("playwright.sync_api")

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
DESKTOP = {"width": 1280, "height": 800}
PHONE = {"width": 390, "height": 844}
CSRF_RE = re.compile(r'name="csrf" content="([^"]+)"')

ADMIN = {"username": "admin@example.com", "password": "password1", "name": "Ada"}


def pytest_collection_modifyitems(items):
    for item in items:
        if HERE in Path(item.fspath).parents:
            item.add_marker(pytest.mark.browser)


def free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


class Server:
    """The app in a gunicorn process of its own, with an empty data directory."""

    def __init__(self, data_dir: Path, **env):
        self.data_dir = data_dir
        self.port = free_port()
        self.url = f"http://127.0.0.1:{self.port}"
        self.env = {
            "DATA_DIR": str(data_dir),
            "SECRET_KEY": "browser-tests",
            "WORKER_MINUTES": "0",
            "KDF_ITERATIONS": "1000",  # the browser derives as many times as tests sign in
            **env,
        }

    def __enter__(self):
        import os

        env = {**os.environ, **self.env}
        env.pop("WERKZEUG_RUN_MAIN", None)
        self.proc = subprocess.Popen(
            [sys.executable, str(HERE / "serve.py"), str(self.port)], cwd=ROOT, env=env
        )
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            try:
                if requests.get(self.url + "/healthz", timeout=1).ok:
                    return self
            except requests.RequestException:
                pass
            if self.proc.poll() is not None:
                raise RuntimeError("the test server exited")
            time.sleep(0.05)
        raise RuntimeError("the test server did not come up")

    def __exit__(self, *exc):
        self.proc.terminate()
        try:
            self.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.proc.kill()


class _ServerRef:
    def __init__(self, url: str):
        self.url = url


class Api:
    """An HTTP client with its own session and end-to-end keys, for arranging
    data: it seals what it sends as the web client does (tests/e2e_client.py)."""

    def __init__(self, server: Server):
        from tests.e2e_client import Person, RequestsTransport

        self.base = server.url
        self.http = requests.Session()
        self.token = CSRF_RE.search(self.http.get(self.base + "/login").text).group(1)
        self.person = Person(RequestsTransport(self.http, self.base, self.token), "")
        self.email = self.password = None

    def post(self, path: str, body: dict | None = None) -> dict:
        return self.send("POST", path, body)

    def get(self, path: str) -> dict:
        resp = self.http.get(self.base + path, headers={"X-CSRF": self.token})
        assert resp.ok, f"{path}: {resp.status_code}"
        return resp.json()

    def send(self, method: str, path: str, body: dict | None = None) -> dict:
        resp = self.http.request(method, self.base + path, json=body or {}, headers={"X-CSRF": self.token})
        assert resp.ok, f"{method} {path}: {resp.status_code} {resp.text[:200]}"
        return resp.json()

    def _as(self, email: str, password: str) -> "Api":
        self.email, self.password = email, password
        self.person.email, self.person.password = email, password
        return self

    def auth_for(self, email: str, password: str = "password1") -> str:
        """The sign-in secret for an account an admin makes or resets."""
        pre = self.get(f"/api/v1/auth/prelogin?email={email}")
        return tc.derive(password, tc.b64d(pre["salt"]), pre["iterations"])[0]

    def setup(self, **fields) -> "Api":
        self._as(ADMIN["username"], ADMIN["password"])
        auth, backupk = self.person.auth()
        body = {"username": ADMIN["username"], "name": ADMIN["name"], "auth": auth}
        made = self.post("/setup", {**body, "registration_open": True, "worker_minutes": 15, **fields})
        self.person._unlock(made, backupk)
        return self

    def login(self, username: str, password: str) -> "Api":
        self._as(username, password).person.login()
        return self

    def conversation(self, name: str = "general") -> dict:
        """A conversation of the signed-in person's, by channel name."""
        convs = self.get("/api/v1/conversations")["conversations"]
        return next(c for c in convs if c["name"] == name)

    def message(self, text: str, conv: str = "general", **extra) -> dict:
        """A message sealed as the web client seals it."""
        conv_id = self.conversation(conv)["id"] if isinstance(conv, str) else conv
        return self.person.send(conv_id, text, **extra)

    def messages(self, count: int, prefix: str = "Message", conv: str = "general") -> list[dict]:
        return [self.message(f"{prefix} {n:03d}", conv) for n in range(count)]

    def share_keys(self) -> int:
        """What a member's open app does in the background: share keys with
        members who lack them."""
        return self.person.share_keys()

    def register(self, email: str, name: str = "", password: str = "password1") -> "Api":
        """Another account, signed in on a session of its own, keys made."""
        other = Api(_ServerRef(self.base))._as(email, password)
        # Sign-up asks for a full name; without one, the email's first part.
        other.person.register(name or email.split("@")[0].title())
        return other

    def cookies(self) -> list[dict]:
        return [{"name": c.name, "value": c.value, "url": self.base} for c in self.http.cookies]


FAKE_TURNSTILE = (HERE / "fake_turnstile.js").read_text()


@pytest.fixture(scope="session")
def playwright():
    with playwright_api.sync_playwright() as pw:
        yield pw


@pytest.fixture(scope="session")
def browser(playwright):
    browser = playwright.chromium.launch()
    yield browser
    browser.close()


@pytest.fixture()
def server(tmp_path):
    with Server(tmp_path / "data") as running:
        yield running


@pytest.fixture()
def api(server) -> Api:
    """The admin, set up through the wizard and signed in over HTTP."""
    return Api(server).setup()


@pytest.fixture(scope="session")
def css_usage():
    import os

    from .css_usage import CssUsage

    usage = CssUsage(os.environ.get("CSS_COVERAGE"))
    yield usage
    usage.write()


@pytest.fixture()
def new_page(browser, server, css_usage):
    """Make a page, optionally signed in as an Api's session.

    With stub_cloudflare, Cloudflare's widget script is replaced by
    fake_turnstile.js. It is off by default because routing any request turns
    off the browser's HTTP cache, and a reload that refetches the font lays
    the page out late.
    """
    contexts, errors, watched = [], [], []

    def make(api: Api | None = None, viewport=None, color_scheme="light", stub_cloudflare=False, **options):
        context = browser.new_context(
            base_url=server.url, viewport=viewport or DESKTOP, color_scheme=color_scheme, **options
        )
        context.set_default_timeout(5000)
        if stub_cloudflare:
            context.route(
                "https://challenges.cloudflare.com/**",
                lambda route: route.fulfill(
                    status=200,
                    content_type="text/javascript",
                    body=FAKE_TURNSTILE.replace("GOOD_TOKEN", GOOD_TOKEN),
                ),
            )
        page = context.new_page()
        if api is not None:
            sign_in(page, api)
        page.on("pageerror", lambda err: errors.append(f"{page.url}: {err}"))
        watched.append(css_usage.watch(page))
        contexts.append(context)
        return page

    yield make
    for item in watched:
        css_usage.collect(item)
    for context in contexts:
        context.close()
    assert not errors, "JavaScript errors:\n" + "\n".join(errors)


def sign_in(page, api) -> None:
    """Sign in through the page, as a person does, so the browser holds the
    account's keys (a copied cookie would leave it locked)."""
    page.goto("/login")
    page.fill('input[name="username"]', api.email)
    page.fill('input[name="password"]', api.password)
    page.get_by_role("button", name="Sign in").click()
    page.wait_for_url(lambda url: "/login" not in url)


@pytest.fixture()
def page(new_page, api):
    """The admin's browser, on the desktop, at the app."""
    page = new_page(api)
    page.goto("/app")
    page.wait_for_selector("#conv-title .conv-title-text")
    return page


def message(page, text):
    """A message in the open conversation or thread, by its text."""
    return page.locator(".msg", has_text=text)


def open_conversation(page, name):
    """Click a conversation in the sidebar and wait until its header shows it."""
    page.locator("#sidebar .sideitem", has_text=name).first.click()
    playwright_api.expect(page.locator("#conv-title")).to_contain_text(name)


# Short enough that the About pane overflows whatever an app's changelog holds.
SHORT = {"width": 1280, "height": 420}


def scroll_partway(pane) -> int:
    """Scroll a pane as far as 250px, or as far as it goes, and say where."""
    reach = pane.evaluate("p => p.scrollHeight - p.clientHeight")
    assert reach > 0, "the pane has nothing to scroll"
    target = min(250, reach)
    pane.evaluate(f"p => p.scrollTop = {target}")
    return target


def wait_for_reload(page, action):
    """Run an action that reloads the page, and wait until the new one has run its scripts."""
    with page.expect_navigation(wait_until="load"):
        action()
