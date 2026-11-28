"""The scenes of the visual baseline: the browser's pages (setup, the public
page, the admin console's sign-in and the console itself), each a function
registered with @shot. test_visual.py seeds the data they show and compares
what they draw."""

from playwright.sync_api import expect

from .conftest import DESKTOP, PHONE

SHOTS = {}


def shot(name, viewport=DESKTOP, user="admin", fresh=False):
    def register(scene):
        SHOTS[name] = (viewport, user, fresh, scene)
        return scene

    return register


# ———— pages ————


@shot("login", user=None)
def _login(page):
    page.goto("/admin/login")


@shot("setup-welcome", user=None, fresh=True)
def _setup(page):
    page.goto("/setup")


@shot("landing", user=None)
def _landing(page):
    page.goto("/")


@shot("error-404")
def _error(page):
    page.goto("/no-such-page")


# ———— the admin console ————


def console(page, where):
    page.goto("/admin" if where == "overview" else f"/admin/{where}")
    if where == "people":
        expect(page.locator("#admin-people .person").first).to_be_visible()


for _where in ("overview", "people", "settings", "connect", "security"):

    @shot(f"admin-{_where}")
    def _console(page, where=_where):
        console(page, where)


# ———— phones ————


@shot("phone-login", viewport=PHONE, user=None)
def _phone_login(page):
    page.goto("/admin/login")


@shot("phone-landing", viewport=PHONE, user=None)
def _phone_landing(page):
    page.goto("/")


@shot("phone-admin-people", viewport=PHONE)
def _phone_admin(page):
    console(page, "people")
