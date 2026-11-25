"""Every admin action, from Settings > Admin."""

import re

from playwright.sync_api import expect

from .conftest import Api


def admin_section(page):
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    page.locator('.settings-navitem[data-section="admin"]').click()
    expect(page.locator('.settings-pane[data-pane="admin"]')).to_be_visible()
    expect(page.locator("#admin-people .person").first).to_be_visible()


def row(page, username):
    return page.locator(f'.person[data-username="{username}"]')


def test_registration(page, api, server):
    admin_section(page)
    page.locator("#reg-open").uncheck()
    expect(page.locator("#toast")).to_have_text("Registration is closed")
    assert "Create an account" not in Api(server).http.get(server.url + "/login").text
    page.locator("#reg-open").check()
    expect(page.locator("#toast")).to_have_text("Registration is open")


def test_instance_settings(page, api):
    admin_section(page)
    page.fill("#inst-worker", "30")
    page.locator("#inst-worker").press("Tab")
    expect(page.locator("#toast")).to_have_text("Background interval saved")
    page.fill("#inst-upload", "0")
    page.locator("#inst-upload").press("Tab")
    expect(page.locator("#toast")).to_have_text("The largest upload must be between 1 and 4096.")
    expect(page.locator("#toast")).to_have_class(re.compile(r"toast--error"))
    page.fill("#inst-upload", "50")
    page.locator("#inst-upload").press("Tab")
    expect(page.locator("#toast")).to_have_text("Largest upload saved")
    page.reload()
    expect(page.locator("#inst-worker")).to_have_value("30")
    expect(page.locator("#inst-upload")).to_have_value("50")


def test_the_instance_numbers(page, api):
    admin_section(page)
    expect(page.locator('[data-stat="messages"]')).to_have_text("0")
    api.message("One")
    api.register("grace@example.com", "Grace Hopper")
    # Fetched afresh each time the section comes into view.
    page.locator('.settings-navitem[data-section="profile"]').click()
    page.locator('.settings-navitem[data-section="admin"]').click()
    expect(page.locator('[data-stat="messages"]')).to_have_text("1")
    expect(page.locator('[data-stat="people"]')).to_have_text("2")
    expect(page.locator('[data-stat="channels"]')).to_have_text("2")


def test_the_people_list_and_its_search(page, api):
    api.register("grace@example.com", "Grace Hopper").message("Hello")
    admin_section(page)
    grace = row(page, "grace@example.com")
    expect(grace.locator(".manage-title")).to_have_text("Grace Hopper")
    expect(grace.locator(".manage-sub")).to_have_text(
        re.compile(r"^Member · grace@example\.com · joined .+ · 1\smessage$")
    )
    expect(row(page, "admin@example.com").locator(".manage-title")).to_contain_text("you")
    page.fill("#admin-search", "HOPP")
    expect(page.locator("#admin-people .person")).to_have_count(1)
    page.fill("#admin-search", "nobody")
    expect(page.locator("#admin-people .person")).to_have_count(0)
    expect(page.locator("#admin-people-empty")).to_be_visible()
    page.fill("#admin-search", "")
    expect(page.locator("#admin-people .person")).to_have_count(2)


def test_adding_a_person(page, api):
    admin_section(page)
    form = page.locator("#admin-adduser")
    expect(form).to_be_hidden()
    page.get_by_role("button", name="Add a person").click()
    page.fill("#au-name", "Grace Hopper")
    page.fill("#au-email", "admin@example.com")
    page.fill("#au-password", "password1")
    form.get_by_role("button", name="Create account").click()
    expect(page.locator("#au-error")).to_have_text("An account with that email already exists.")
    page.fill("#au-email", "grace@example.com")
    page.check("#au-admin")
    form.get_by_role("button", name="Create account").click()
    expect(page.locator("#toast")).to_have_text("Account created for grace@example.com")
    expect(form).to_be_hidden()
    grace = row(page, "grace@example.com")
    expect(grace.locator(".manage-sub")).to_have_text(re.compile(r"^Admin · "))
    assert any(u["email"] == "grace@example.com" for u in api.get("/admin/users")["users"])


def test_resetting_a_password(page, api, server):
    api.post("/admin/users", {"username": "bob@example.com", "password": "password1", "name": "Bob"})
    admin_section(page)
    bob = row(page, "bob@example.com")
    bob.get_by_role("button", name="Reset password").click()
    field = bob.get_by_role("textbox", name="New password for bob@example.com")
    expect(field).to_be_focused()
    field.fill("short")
    bob.get_by_role("button", name="Set password", exact=True).click()
    expect(bob.locator(".form-error")).to_have_text("Passwords need at least 8 characters.")
    field.fill("password9")
    bob.get_by_role("button", name="Set password", exact=True).click()
    expect(page.locator("#toast")).to_have_text("Password reset for bob@example.com")
    expect(field).to_have_count(0)
    Api(server).login("bob@example.com", "password9")
    # Escape closes the form and leaves the window open.
    bob.get_by_role("button", name="Reset password").click()
    page.keyboard.press("Escape")
    expect(bob.locator(".person-reset")).to_have_count(0)
    expect(page.locator("#settings-modal")).to_be_visible()


def test_toggling_admin(page, api):
    api.post("/admin/users", {"username": "bob@example.com", "password": "password1", "name": "Bob"})
    admin_section(page)
    me = row(page, "admin@example.com")
    expect(me.get_by_role("button", name=re.compile("admin"))).to_have_count(0)
    expect(me.get_by_role("button", name="Deactivate")).to_have_count(0)
    bob = row(page, "bob@example.com")
    bob.get_by_role("button", name="Make admin").click()
    expect(bob.locator(".manage-sub")).to_have_text(re.compile(r"^Admin · "))
    bob.get_by_role("button", name="Remove admin").click()
    expect(bob.locator(".manage-sub")).to_have_text(re.compile(r"^Member · "))
    assert not next(u for u in api.get("/admin/users")["users"] if u["name"] == "Bob")["is_admin"]


def test_deactivating_with_undo(page, api, server):
    api.post("/admin/users", {"username": "bob@example.com", "password": "password1", "name": "Bob"})
    admin_section(page)
    bob = row(page, "bob@example.com")
    bob.get_by_role("button", name="Deactivate").click()
    expect(page.locator("#toast")).to_contain_text("Deactivated Bob")
    expect(bob).to_have_class(re.compile(r"\bis-deactivated\b"))
    expect(bob.locator(".manage-title")).to_contain_text("deactivated")
    stranger = Api(server)
    refused = stranger.http.post(
        server.url + "/login",
        data={"_csrf": stranger.token, "username": "bob@example.com", "password": "password1"},
    )
    assert "This account has been deactivated." in refused.text
    page.locator("#toast").get_by_role("button", name="Undo").click()
    expect(bob).not_to_have_class(re.compile(r"\bis-deactivated\b"))
    expect(bob.get_by_role("button", name="Deactivate")).to_be_visible()
    Api(server).login("bob@example.com", "password1")


def test_a_plain_account_has_no_admin_sections(new_page, api, server):
    api.post("/admin/users", {"username": "bob@example.com", "password": "password1"})
    bob = Api(server).login("bob@example.com", "password1")
    page = new_page(bob)
    page.goto("/")
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    # Workspace holds only Emoji, which everyone may add to; no admin sections.
    expect(page.locator(".settings-nav-label")).to_have_text(["Personal", "Workspace"])
    expect(page.locator('.settings-navitem[data-section="security"]')).to_have_count(0)
    expect(page.locator('.settings-navitem[data-section="admin"]')).to_have_count(0)
    expect(page.locator("#reg-open")).to_have_count(0)
    expect(page.locator("#ts-form")).to_have_count(0)
    assert bob.http.get(server.url + "/admin/users", headers={"X-CSRF": bob.token}).status_code == 403
