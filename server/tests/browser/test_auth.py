"""The setup wizard, signing in and out, and registration, in the browser."""

import re

from playwright.sync_api import expect

from .conftest import ADMIN, Api


def wizard_account(page):
    step = page.locator('.wiz-step[data-step="1"]')
    expect(step).to_have_class("wiz-step is-active")
    expect(page.locator("#wiz-name")).to_be_focused()
    step.get_by_role("button", name="Continue").click()
    expect(page.locator("#wiz-error-1")).to_have_text("Enter your full name.")
    page.fill("#wiz-name", "Ada")
    page.fill("#wiz-email", "not-an-email")
    step.get_by_role("button", name="Continue").click()
    expect(page.locator("#wiz-error-1")).to_have_text("Enter a valid email address.")
    page.fill("#wiz-email", "admin@example.com")
    page.fill("#wiz-password", "short")
    step.get_by_role("button", name="Continue").click()
    expect(page.locator("#wiz-error-1")).to_have_text("Passwords need at least 8 characters.")
    page.fill("#wiz-password", "password1")
    page.fill("#wiz-confirm", "password2")
    step.get_by_role("button", name="Continue").click()
    expect(page.locator("#wiz-error-1")).to_have_text("Passwords don't match.")
    page.fill("#wiz-confirm", "password1")
    step.get_by_role("button", name="Continue").click()
    expect(page.locator("#wiz-error-1")).to_be_hidden()
    expect(page.locator(".wiz-dot.is-active")).to_have_count(3)


def wizard_instance(page):
    step = page.locator('.wiz-step[data-step="2"]')
    step.get_by_role("button", name="Back").click()
    expect(page.locator('.wiz-step[data-step="1"]')).to_have_class("wiz-step is-active")
    page.locator('.wiz-step[data-step="1"]').get_by_role("button", name="Continue").click()
    page.uncheck("#wiz-registration")
    page.fill("#wiz-upload", "50")
    page.fill("#wiz-worker", "99999")
    step.get_by_role("button", name="Create the server").click()
    expect(page.locator("#wiz-error-2")).to_have_text(
        "The background interval must be between 0 and 1440 minutes."
    )
    page.fill("#wiz-worker", "0")
    step.get_by_role("button", name="Create the server").click()


def wizard_ready(page):
    step = page.locator('.wiz-step[data-step="3"]')
    expect(step).to_have_class("wiz-step is-active")
    expect(step).to_contain_text("#general")
    # Sign-up was turned off, so there is no link to share.
    expect(page.locator("#wiz-invite")).to_be_hidden()
    expect(page.locator("#wiz-invite-closed")).to_be_visible()
    page.get_by_role("button", name="Open Flaq").click()


def test_the_setup_wizard(new_page, server):
    page = new_page()
    page.goto("/app")
    expect(page).to_have_url(server.url + "/setup")
    expect(page.locator(".wiz-step.is-active .wiz-title")).to_have_text("Welcome to Flaq")
    expect(page.locator(".wiz-step.is-active")).to_contain_text("#general and #random")
    page.get_by_role("button", name="Get started").click()
    wizard_account(page)
    wizard_instance(page)
    wizard_ready(page)

    expect(page).to_have_url(re.compile(re.escape(server.url) + r"/app(/c/\d+)?$"))
    expect(page.locator("#sidebar .sideitem", has_text="general")).to_have_count(1)
    expect(page.locator("#sidebar .sideitem", has_text="random")).to_have_count(1)
    expect(page.locator("#user-name")).to_have_text("Ada")
    page.goto("/admin/settings")
    expect(page.locator("#reg-open")).not_to_be_checked()
    expect(page.locator("#inst-worker")).to_have_value("0")
    expect(page.locator("#inst-upload")).to_have_value("50")


def test_the_invite_link_when_sign_up_is_open(new_page, server):
    page = new_page()
    page.goto("/setup")
    page.get_by_role("button", name="Get started").click()
    for field, value in (
        ("#wiz-name", "Ada"),
        ("#wiz-email", "a@example.com"),
        ("#wiz-password", "password1"),
    ):
        page.fill(field, value)
    page.fill("#wiz-confirm", "password1")
    page.locator('.wiz-step[data-step="1"]').get_by_role("button", name="Continue").click()
    page.get_by_role("button", name="Create the server").click()
    expect(page.locator("#wiz-invite-url")).to_have_text(server.url + "/register")


def test_signing_in_and_out(new_page, server):
    Api(server).setup()
    page = new_page()
    page.goto("/app")
    expect(page).to_have_url(server.url + "/login?next=/app")
    expect(page.locator('input[name="username"]')).to_be_focused()
    page.fill('input[name="username"]', ADMIN["username"])
    page.fill('input[name="password"]', "wrong-password")
    page.get_by_role("button", name="Sign in").click()
    expect(page.locator(".auth-form .form-error")).to_have_text("Wrong email or password.")
    expect(page.locator('input[name="username"]')).to_have_value(ADMIN["username"])
    expect(page.locator('input[name="password"]')).to_be_focused()  # selected, ready to type again
    page.locator('input[name="password"]').press_sequentially("x")
    expect(page.locator(".auth-form .form-error")).to_be_hidden()

    page.fill('input[name="password"]', ADMIN["password"])
    page.get_by_role("button", name="Sign in").click()
    expect(page.locator("#conv-title")).to_contain_text("general")
    expect(page.locator("#unlock-modal")).to_be_hidden()

    page.get_by_role("button", name="Sign out").click()
    expect(page).to_have_url(server.url + "/login")
    # Signing out forgets this browser's keys.
    assert page.evaluate("""() => new Promise(r => { const q = indexedDB.open('flaq-e2e');
        q.onsuccess = () => { const g = q.result.transaction('identity').objectStore('identity').get('me');
        g.onsuccess = () => r(g.result === undefined); }; })""")
    page.goto("/app/saved")
    expect(page).to_have_url(server.url + "/login?next=/app/saved")
    page.fill('input[name="username"]', ADMIN["username"])
    page.fill('input[name="password"]', ADMIN["password"])
    page.get_by_role("button", name="Sign in").click()
    expect(page).to_have_url(server.url + "/app/saved")


def test_the_button_says_what_it_is_doing_while_the_password_is_worked_on(new_page, server):
    Api(server).setup()
    page = new_page()
    page.goto("/login")
    # Hold the sign-in itself, so the busy state stays long enough to see.
    held = []
    page.route("**/login", lambda route: held.append(route))
    page.fill('input[name="username"]', ADMIN["username"])
    page.fill('input[name="password"]', ADMIN["password"])
    button = page.locator(".auth-form [type=submit]")
    button.click()
    expect(button).to_be_disabled()
    expect(button.locator(".btn-busy")).to_have_text("Signing in…")
    button.click(force=True)  # a second press while busy sends nothing more
    page.wait_for_timeout(100)
    assert len(held) == 1
    held[0].continue_()
    expect(page.locator("#conv-title")).to_contain_text("general")


def test_without_its_script_the_page_says_javascript_is_needed(new_page, server):
    Api(server).setup()
    page = new_page(java_script_enabled=False)
    page.goto("/login")
    page.fill('input[name="username"]', ADMIN["username"])
    page.fill('input[name="password"]', ADMIN["password"])
    page.get_by_role("button", name="Sign in").click()
    expect(page.locator(".flash--error")).to_contain_text(
        "Flaq needs JavaScript to keep your messages encrypted."
    )


def test_a_failing_app_module_doesnt_stop_signing_in(browser, server):
    """The sign-in page loads its own script, apart from app.js and everything it imports."""
    Api(server).setup()
    context = browser.new_context(base_url=server.url)
    page = context.new_page()
    broken = 'import { nothing } from "./store.js";'
    page.route(
        "**/static/js/app.js*", lambda route: route.fulfill(content_type="text/javascript", body=broken)
    )
    page.goto("/login")
    page.fill('input[name="username"]', ADMIN["username"])
    page.fill('input[name="password"]', ADMIN["password"])
    page.get_by_role("button", name="Sign in").click()
    page.wait_for_url(server.url + "/app")
    context.close()


def test_a_deactivated_account_is_told_so(new_page, api, server):
    api.post(
        "/admin/users",
        {"username": "bob@example.com", "auth": api.auth_for("bob@example.com"), "name": "Bob"},
    )
    bob = next(u for u in api.get("/admin/users")["users"] if u["name"] == "Bob")
    api.post(f"/admin/users/{bob['id']}/active", {"active": False})
    page = new_page()
    page.goto("/login")
    page.fill('input[name="username"]', "bob@example.com")
    page.fill('input[name="password"]', "password1")
    page.get_by_role("button", name="Sign in").click()
    expect(page.locator(".auth-form .form-error")).to_have_text(
        "This account has been deactivated. Ask an admin of this server to reactivate it."
    )


def test_registration_open(new_page, server):
    Api(server).setup()
    page = new_page()
    page.goto("/login")
    page.get_by_role("link", name="Create an account").click()
    expect(page).to_have_url(server.url + "/register")
    expect(page.locator('input[name="name"]')).to_be_focused()
    page.fill('input[name="name"]', "Grace")
    page.fill('input[name="username"]', "grace@example.com")
    page.fill('input[name="password"]', "password1")
    page.fill('input[name="confirm"]', "password2")
    page.get_by_role("button", name="Create account").click()
    expect(page.locator(".auth-form .form-error")).to_have_text("Passwords don't match.")
    expect(page.locator('input[name="name"]')).to_have_value("Grace")
    page.fill('input[name="password"]', "password1")
    page.fill('input[name="confirm"]', "password1")
    page.get_by_role("button", name="Create account").click()
    expect(page.locator("#user-name")).to_have_text("Grace")
    expect(page.locator("#sidebar .sideitem", has_text="general")).to_have_count(1)
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    # Server holds only Emoji, which everyone may add to; no admin sections.
    expect(page.locator(".settings-nav-label")).to_have_text(["Personal", "Server"])
    expect(page.locator('.settings-navitem[data-section="security"]')).to_have_count(0)


def test_registration_closed(new_page, server):
    Api(server).setup(registration_open=False)
    page = new_page()
    page.goto("/login")
    expect(page.get_by_role("link", name="Create an account")).to_have_count(0)
    page.goto("/register")
    expect(page).to_have_url(server.url + "/login")
    expect(page.locator(".flash--error")).to_have_text("Registration is closed on this server.")


# What a browser reports on a plain-HTTP page away from localhost, where it
# offers no encryption. The suite's server is on localhost, so it is pretended.
PLAIN_HTTP = 'Object.defineProperty(window, "isSecureContext", { get: () => false });'
NEEDS_HTTPS = "Flaq can only encrypt on a page opened over HTTPS"


def test_over_plain_http_the_wizard_says_https_is_needed_first(new_page, server):
    page = new_page()
    page.add_init_script(PLAIN_HTTP)
    page.goto("/setup")
    expect(page.locator("#wiz-error-0")).to_contain_text(NEEDS_HTTPS)
    expect(page.get_by_role("button", name="Get started")).to_be_disabled()


def test_over_plain_http_signing_in_says_https_is_needed(new_page, server):
    Api(server).setup()
    page = new_page()
    page.add_init_script(PLAIN_HTTP)
    page.goto("/login")
    page.fill('input[name="username"]', ADMIN["username"])
    page.fill('input[name="password"]', ADMIN["password"])
    page.get_by_role("button", name="Sign in").click()
    expect(page.get_by_text(NEEDS_HTTPS)).to_be_visible()
