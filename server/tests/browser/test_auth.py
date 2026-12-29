"""The setup wizard and the admin console's sign-in and sign-out, in the browser."""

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
    expect(page.locator("#wiz-error-1")).to_have_text("Passwords do not match.")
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


def wizard_ready(page, server):
    step = page.locator('.wiz-step[data-step="3"]')
    expect(step).to_have_class("wiz-step is-active")
    expect(step).to_contain_text("#general")
    # Sign-up was turned off: the address is still what people add in the app.
    expect(page.locator("#wiz-invite-url")).to_have_text(server.url)
    expect(page.locator("#wiz-invite-closed")).to_be_visible()
    expect(page.locator("#wiz-invite-open")).to_be_hidden()
    page.get_by_role("button", name="Open the admin console").click()


def test_the_setup_wizard(new_page, server):
    page = new_page()
    page.goto("/admin")
    expect(page).to_have_url(server.url + "/setup")
    expect(page.locator(".wiz-step.is-active .wiz-title")).to_have_text("Welcome to Flaq")
    expect(page.locator(".wiz-step.is-active")).to_contain_text("#general and #random")
    page.get_by_role("button", name="Get started").click()
    wizard_account(page)
    wizard_instance(page)
    wizard_ready(page, server)

    expect(page).to_have_url(server.url + "/admin")
    expect(page.locator(".admin-title")).to_have_text("Overview")
    page.goto("/admin/settings")
    expect(page.locator("#reg-open")).not_to_be_checked()
    expect(page.locator("#inst-worker")).to_have_value("0")
    expect(page.locator("#inst-upload")).to_have_value("50")
    # The admin's own app makes their keys on its first sign-in.
    assert Api(server).login(ADMIN["username"], "password1").person.version == 1


def test_the_address_when_sign_up_is_open(new_page, server):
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
    expect(page.locator("#wiz-invite-url")).to_have_text(server.url)
    expect(page.locator("#wiz-invite-open")).to_be_visible()


def test_signing_in_and_out(new_page, server):
    Api(server).setup()
    page = new_page()
    page.goto("/admin/people")
    expect(page).to_have_url(server.url + "/admin/login?next=/admin/people")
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
    expect(page).to_have_url(server.url + "/admin/people")
    page.get_by_role("button", name="Sign out").click()
    page.locator("#sign-out-ask").get_by_role("button", name="Sign out").click()
    expect(page).to_have_url(server.url + "/admin/login")


def test_the_button_says_what_it_is_doing_while_the_password_is_worked_on(new_page, server):
    Api(server).setup()
    page = new_page()
    page.goto("/admin/login")
    # Hold the sign-in itself, so the busy state stays long enough to see.
    held = []
    page.route(
        "**/admin/login",
        lambda route: held.append(route) if route.request.method == "POST" else route.continue_(),
    )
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
    expect(page).to_have_url(server.url + "/admin")


def test_without_its_script_the_page_says_javascript_is_needed(new_page, server):
    Api(server).setup()
    page = new_page(java_script_enabled=False)
    page.goto("/admin/login")
    page.fill('input[name="username"]', ADMIN["username"])
    page.fill('input[name="password"]', ADMIN["password"])
    page.get_by_role("button", name="Sign in").click()
    expect(page.locator(".flash--error")).to_contain_text("Flaq needs JavaScript to sign in")


def test_a_deactivated_admin_is_told_so(new_page, api, server):
    body = {
        "username": "bob@example.com",
        "auth": api.auth_for("bob@example.com"),
        "name": "Bob",
        "is_admin": True,
    }
    api.post("/admin/users", body)
    bob = next(u for u in api.get("/admin/users")["users"] if u["name"] == "Bob")
    api.post(f"/admin/users/{bob['id']}/active", {"active": False})
    page = new_page()
    page.goto("/admin/login")
    page.fill('input[name="username"]', "bob@example.com")
    page.fill('input[name="password"]', "password1")
    page.get_by_role("button", name="Sign in").click()
    expect(page.locator(".auth-form .form-error")).to_have_text(
        "This account has been deactivated. Ask an admin of this server to reactivate it."
    )


def test_an_app_opens_the_console_already_signed_in(new_page, api, server):
    url = api.person.ok("POST", "/api/v1/admin/session")["url"]
    page = new_page()
    page.goto(url)
    expect(page).to_have_url(server.url + "/admin")
    expect(page.locator(".admin-title")).to_have_text("Overview")


def test_an_old_console_link_goes_to_sign_in(new_page, server):
    Api(server).setup()
    page = new_page()
    page.goto("/admin/enter?code=nonsense")
    expect(page).to_have_url(server.url + "/admin/login")
    expect(page.locator(".flash--error")).to_contain_text("That link has expired.")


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
    page.goto("/admin/login")
    page.fill('input[name="username"]', ADMIN["username"])
    page.fill('input[name="password"]', ADMIN["password"])
    page.get_by_role("button", name="Sign in").click()
    expect(page.get_by_text(NEEDS_HTTPS)).to_be_visible()
