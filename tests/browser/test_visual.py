"""The visual baseline: every screen, dialog and settings section, on the
desktop, a phone and between the breakpoints, in light and dark (visual.py
compares). The data is fixed, dates included, and uses no emoji, whose fonts
differ by machine. Masked: the version and the changelog, which change with
each release, and monospace text, which is in the system's own font.
"""

import sqlite3
from contextlib import closing

import pytest
from playwright.sync_api import expect

from .conftest import DESKTOP, PHONE, Api, Server, sign_in
from .visual import compare

# Between the breakpoints: 1000px is past 1180 (the thread pane overlays)
# but not 900, 820px past 900 too (the sidebar is a drawer).
TABLET = {"width": 820, "height": 1000}
SMALL = {"width": 1000, "height": 800}
MASKS = [
    ".settings-nav-version",
    ".about-version",
    ".release-list",
    ".md-code",
    ".md-pre",
    "p:has(code)",
    "code",
]
SECTIONS = [
    "profile",
    "preferences",
    "notifications",
    "account",
    "devices",
    "emoji",
    "admin",
    "security",
    "about",
]
CHAT = [
    ("admin", "Morning all. The *deploy* went out at nine and everything looks _green_."),
    ("bob", "Nice. I'm looking at the queue latency next, graph at https://example.com/dash"),
    ("bob", "> latency is up 12% since Tuesday\nI think it's the new retry policy."),
    ("admin", "Thanks <@{bob}>, can you write up what you find in <#{random}>?"),  # tokens, as apps send them
    ("bob", "Will do."),
]


def _seed(admin: Api, bob: Api) -> None:
    ids = {"bob": bob.person.id, "random": admin.conversation("random")["id"]}
    for who, text in CHAT:
        (admin if who == "admin" else bob).message(text.format(**ids))
    root = admin.message("Who can review the release notes today?")
    bob.message("I can, after lunch.", thread_id=root["id"])
    admin.message("Thank you!", thread_id=root["id"])
    dm = admin.post("/api/v1/dms", {"user_ids": [bob.get("/api/v1/me")["user"]["id"]]})["conversation"]
    bob.message("Got a minute for the release notes?", dm["id"])
    admin.post("/api/v1/channels", {"name": "design", "purpose": "Mockups, reviews and the style guide."})


@pytest.fixture(scope="module")
def shots_server(tmp_path_factory):
    """One instance with fixed data for every shot in this module."""
    with Server(tmp_path_factory.mktemp("visual")) as server:
        admin = Api(server).setup(worker_minutes=15)
        bob_auth = admin.auth_for("bob@example.com")
        admin.post("/admin/users", {"username": "bob@example.com", "auth": bob_auth, "name": "Bob Ortiz"})
        bob = Api(server).login("bob@example.com", "password1")
        _seed(admin, bob)
        admin.share_keys(), bob.share_keys()
        with closing(sqlite3.connect(server.data_dir / "flaq.db")) as db:
            db.execute("UPDATE users SET created_at = '2024-01-15 09:00:00.000000'")
            db.execute(
                "UPDATE messages SET created_at = datetime('2024-03-01 09:00', '+' || (id * 3) || ' minutes')"
            )
            db.execute(
                "UPDATE messages SET last_reply_at = datetime('2024-03-01 11:00') WHERE reply_count > 0"
            )
            db.execute(
                "UPDATE conversations SET created_at = '2024-01-15 09:00:00', last_message_at = '2024-03-01 11:00:00'"
            )
            db.commit()
        yield server, {"admin": admin, "bob": bob}


@pytest.fixture(scope="module")
def fresh_server(tmp_path_factory):
    with Server(tmp_path_factory.mktemp("fresh")) as server:
        yield server


SHOTS = {}


def shot(name, viewport=DESKTOP, user="admin", fresh=False):
    def register(scene):
        SHOTS[name] = (viewport, user, fresh, scene)
        return scene

    return register


def at(page, path="/c/1"):
    """A screen of the app, once the socket is up and the screen has drawn."""
    page.goto(path)
    page.wait_for_selector("#me-face .presence.is-active")


def open_settings(page, section, phone=False):
    if phone:
        page.get_by_role("button", name="Open menu").first.click()
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    if section:
        page.locator(f'.settings-navitem[data-section="{section}"]').click()
        expect(page.locator(f'.settings-pane[data-pane="{section}"]')).to_be_visible()


# ———— pages ————


@shot("login", user=None)
def _login(page):
    page.goto("/login")


@shot("register", user=None)
def _register(page):
    page.goto("/register")


@shot("setup-welcome", user=None, fresh=True)
def _setup(page):
    page.goto("/setup")


@shot("error-404")
def _error(page):
    page.goto("/no-such-page")


@shot("conversation")
def _conversation(page):
    at(page)
    expect(page.locator(".msg", has_text="Will do.")).to_be_visible()


@shot("thread")
def _thread(page):
    at(page)
    page.locator(".msg-thread").first.click()
    expect(page.locator("#thread-list .msg", has_text="Thank you!")).to_be_visible()


@shot("dm", user="bob")
def _dm(page):
    at(page, "/c/3")
    expect(page.locator(".msg", has_text="Got a minute")).to_be_visible()


@shot("channels")
def _channels(page):
    at(page, "/channels")
    expect(page.locator("#view")).to_contain_text("design")


@shot("people")
def _people(page):
    at(page, "/people")
    expect(page.locator("#view")).to_contain_text("Bob Ortiz")


@shot("threads", user="bob")
def _threads(page):
    at(page, "/threads")
    expect(page.locator("#view")).to_contain_text("release notes")


@shot("search")
def _search(page):
    at(page, "/search?q=release")
    expect(page.locator("#view .msg").first).to_be_visible()


@shot("switcher")
def _switcher(page):
    at(page)
    page.keyboard.press("Control+k")
    page.keyboard.type("de")
    expect(page.locator("dialog[open]")).to_contain_text("design")


@shot("new-channel")
def _new_channel(page):
    at(page)
    page.locator("#sb-channels").get_by_role("button", name="New channel").click()
    page.keyboard.type("Team Updates")


@shot("details")
def _details(page):
    at(page)
    page.locator("#conv-title").click()
    expect(page.locator("dialog[open]")).to_contain_text("general")


for _section in SECTIONS:

    @shot(f"settings-{_section}")
    def _settings(page, section=_section):
        at(page)
        open_settings(page, section)


# ———— phones ————


@shot("phone-login", viewport=PHONE, user=None)
def _phone_login(page):
    page.goto("/login")


@shot("phone-conversation", viewport=PHONE)
def _phone_conversation(page):
    at(page)


@shot("phone-drawer", viewport=PHONE)
def _phone_drawer(page):
    at(page)
    page.get_by_role("button", name="Open menu").first.click()


@shot("phone-thread", viewport=PHONE)
def _phone_thread(page):
    at(page)
    page.locator(".msg-thread").first.click()
    expect(page.locator("#thread-list .msg", has_text="Thank you!")).to_be_visible()


@shot("phone-settings", viewport=PHONE)
def _phone_settings(page):
    at(page)
    open_settings(page, None, phone=True)


for _section in ("profile", "admin"):

    @shot(f"phone-settings-{_section}", viewport=PHONE)
    def _phone_section(page, section=_section):
        at(page)
        open_settings(page, section, phone=True)


# ———— between the breakpoints ————

for _prefix, _viewport in (("tablet", TABLET), ("small", SMALL)):

    @shot(f"{_prefix}-conversation", viewport=_viewport)
    def _mid_conversation(page):
        at(page)

    @shot(f"{_prefix}-thread", viewport=_viewport)
    def _mid_thread(page):
        at(page)
        page.locator(".msg-thread").first.click()
        expect(page.locator("#thread-list .msg", has_text="Thank you!")).to_be_visible()


@pytest.mark.parametrize("theme", ["light", "dark"])
@pytest.mark.parametrize("name", list(SHOTS))
def test_looks_unchanged(browser, shots_server, fresh_server, name, theme):
    viewport, user, fresh, scene = SHOTS[name]
    server, sessions = (fresh_server, {}) if fresh else shots_server
    context = browser.new_context(
        base_url=server.url,
        viewport=viewport,
        color_scheme=theme,
        reduced_motion="reduce",
        locale="en-US",
        timezone_id="UTC",
    )
    context.set_default_timeout(5000)
    errors = []
    try:
        page = context.new_page()
        page.on("pageerror", lambda err: errors.append(str(err)))
        if user:
            sign_in(page, sessions[user])  # through the form, so the browser holds the keys
        scene(page)
        page.wait_for_load_state("networkidle")
        page.evaluate("document.fonts.ready")
        page.mouse.move(0, 0)
        png = page.screenshot(
            animations="disabled", caret="hide", mask=[page.locator(selector) for selector in MASKS]
        )
    finally:
        context.close()
    assert not errors, errors
    compare(png, f"{name}-{theme}")
