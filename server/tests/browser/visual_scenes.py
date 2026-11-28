"""The scenes of the visual baseline: every screen, dialog and settings
section, and the admin console, each a function registered with @shot.
test_visual.py seeds the data they show and compares what they draw."""

from playwright.sync_api import expect

from .conftest import DESKTOP, PHONE

# Between the breakpoints: 1000px is past 1180 (the thread pane overlays)
# but not 900, 820px past 900 too (the sidebar is a drawer).
TABLET = {"width": 820, "height": 1000}
SMALL = {"width": 1000, "height": 800}
SECTIONS = [
    "profile",
    "preferences",
    "notifications",
    "account",
    "devices",
    "emoji",
    "about",
]

SHOTS = {}


def shot(name, viewport=DESKTOP, user="admin", fresh=False):
    def register(scene):
        SHOTS[name] = (viewport, user, fresh, scene)
        return scene

    return register


def at(page, path="/c/1"):
    """A screen of the app, once the socket is up and the screen has drawn."""
    page.goto("/app" + path)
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


@shot("landing", user=None)
def _landing(page):
    page.goto("/")


@shot("landing-signed-in")
def _landing_signed_in(page):
    page.goto("/")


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


# ———— the admin console ————


def console(page, where):
    page.goto("/admin" if where == "overview" else f"/admin/{where}")
    if where == "people":
        expect(page.locator("#admin-people .person").first).to_be_visible()


for _where in ("overview", "people", "settings", "security"):

    @shot(f"admin-{_where}")
    def _console(page, where=_where):
        console(page, where)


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


@shot("phone-settings-profile", viewport=PHONE)
def _phone_section(page):
    at(page)
    open_settings(page, "profile", phone=True)


@shot("phone-landing", viewport=PHONE, user=None)
def _phone_landing(page):
    page.goto("/")


@shot("phone-admin-people", viewport=PHONE)
def _phone_admin(page):
    console(page, "people")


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
