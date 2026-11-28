"""Every admin action, from the console at /admin."""

import re

from PIL import Image
from playwright.sync_api import expect

from .conftest import Api, message


def console(page, where):
    """A page of the admin console; on People, once the list has loaded."""
    page.goto("/admin" if where == "overview" else f"/admin/{where}")
    if where == "people":
        expect(page.locator("#admin-people .person").first).to_be_visible()


def row(page, username):
    return page.locator(f'.person[data-username="{username}"]')


def test_registration(page, api, server):
    console(page, "settings")
    page.locator("#reg-open").uncheck()
    expect(page.locator("#toast")).to_have_text("Registration is closed")
    assert "Create an account" not in Api(server).http.get(server.url + "/login").text
    page.locator("#reg-open").check()
    expect(page.locator("#toast")).to_have_text("Registration is open")


def test_instance_settings(page, api):
    console(page, "settings")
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


def test_the_servers_name_and_icon(page, api, tmp_path):
    console(page, "settings")
    page.fill("#server-name", "The Workshop")
    page.locator("#server-name").press("Tab")
    expect(page.locator("#toast")).to_have_text("Server name saved")
    expect(page.locator("#server-icon")).to_have_text("T")
    icon = tmp_path / "icon.png"
    Image.new("RGB", (120, 80), (40, 160, 90)).save(icon)
    page.locator("#server-icon-file").set_input_files(str(icon))
    expect(page.locator("#server-icon img")).to_be_visible()
    page.click("#server-icon-remove")
    expect(page.locator("#toast")).to_have_text("Icon removed")
    expect(page.locator("#server-icon img")).to_have_count(0)
    assert api.get("/api/v1/server")["server"] == {"name": "The Workshop", "icon_url": None}


def test_the_instance_numbers(page, api):
    console(page, "overview")
    expect(page.locator('[data-stat="messages"]')).to_have_text("0")
    api.message("One")
    api.register("grace@example.com", "Grace Hopper")
    page.reload()
    expect(page.locator('[data-stat="messages"]')).to_have_text("1")
    expect(page.locator('[data-stat="people"]')).to_have_text("2")
    expect(page.locator('[data-stat="channels"]')).to_have_text("2")


def test_the_people_list_and_its_search(page, api):
    api.register("grace@example.com", "Grace Hopper").message("Hello")
    console(page, "people")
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


def test_adding_a_person(page, api, server):
    console(page, "people")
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
    # The password chosen here signs Grace in, and her first sign-in makes her keys.
    assert Api(server).login("grace@example.com", "password1").person.version == 1
    grace = row(page, "grace@example.com")
    expect(grace.locator(".manage-sub")).to_have_text(re.compile(r"^Admin · "))
    assert any(u["email"] == "grace@example.com" for u in api.get("/admin/users")["users"])


def add_bob(api, name="Bob"):
    """An account made as the admin's page makes it: the secret derived for its address."""
    body = {"username": "bob@example.com", "auth": api.auth_for("bob@example.com"), "name": name}
    return api.post("/admin/users", body)


def test_resetting_a_password(page, api, server):
    add_bob(api)
    console(page, "people")
    bob = row(page, "bob@example.com")
    bob.get_by_role("button", name="Reset password").click()
    field = bob.get_by_role("textbox", name="New password for bob@example.com")
    expect(field).to_be_focused()
    expect(bob.locator(".person-reset-note")).to_contain_text("signs Bob out everywhere")
    expect(bob.locator(".person-reset-note")).to_contain_text(
        "unlock again as soon as another member's app is online"
    )
    field.fill("short")
    bob.get_by_role("button", name="Set password", exact=True).click()
    expect(bob.locator(".form-error")).to_have_text("Passwords need at least 8 characters.")
    sent = []
    page.on("request", lambda r: sent.append(r.post_data or "") if r.method == "POST" else None)
    field.fill("password9")
    bob.get_by_role("button", name="Set password", exact=True).click()
    expect(page.locator("#toast")).to_have_text("Password reset for bob@example.com")
    expect(field).to_have_count(0)
    assert sent and not any("password9" in body for body in sent)  # the password never left the page
    Api(server).login("bob@example.com", "password9")
    # Escape closes the form and leaves the window open.
    bob.get_by_role("button", name="Reset password").click()
    page.keyboard.press("Escape")
    expect(bob.locator(".person-reset")).to_have_count(0)
    expect(page).to_have_url(re.compile(r"/admin/people$"))


def test_after_a_reset_their_history_opens_while_a_member_is_online(new_page, page, api, server):
    """The admin's chat page stays open, so Ada's app shares keys with Grace's new identity."""
    grace = api.register("grace@example.com", "Grace Hopper")
    api.share_keys()
    grace.message("Written before the reset")
    admin = new_page(api)
    console(admin, "people")
    who = row(admin, "grace@example.com")
    who.get_by_role("button", name="Reset password").click()
    who.get_by_role("textbox", name="New password for grace@example.com").fill("password9")
    who.get_by_role("button", name="Set password", exact=True).click()
    expect(admin.locator("#toast")).to_have_text("Password reset for grace@example.com")
    graces = new_page(Api(server)._as("grace@example.com", "password9"))
    graces.goto("/app")
    expect(message(graces, "Written before the reset")).to_be_visible(timeout=15000)


def test_toggling_admin(page, api):
    add_bob(api)
    console(page, "people")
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
    add_bob(api)
    console(page, "people")
    bob = row(page, "bob@example.com")
    bob.get_by_role("button", name="Deactivate").click()
    expect(page.locator("#toast")).to_contain_text("Deactivated Bob")
    expect(bob).to_have_class(re.compile(r"\bis-deactivated\b"))
    expect(bob.locator(".manage-title")).to_contain_text("deactivated")
    stranger = Api(server)
    body = {"username": "bob@example.com", "auth": stranger.auth_for("bob@example.com")}
    refused = stranger.http.post(server.url + "/login", json=body, headers={"X-CSRF": stranger.token})
    assert "This account has been deactivated." in refused.json()["error"]
    page.locator("#toast").get_by_role("button", name="Undo").click()
    expect(bob).not_to_have_class(re.compile(r"\bis-deactivated\b"))
    expect(bob.get_by_role("button", name="Deactivate")).to_be_visible()
    Api(server).login("bob@example.com", "password1")


def test_a_plain_account_has_no_admin_sections(new_page, api, server):
    add_bob(api, name="")
    bob = Api(server).login("bob@example.com", "password1")
    page = new_page(bob)
    page.goto("/app")
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    # Server holds only Emoji, which everyone may add to; no admin sections.
    expect(page.locator(".settings-nav-label")).to_have_text(["Personal", "Server"])
    expect(page.locator('.settings-navitem[data-section="security"]')).to_have_count(0)
    expect(page.locator('.settings-navitem[data-section="admin"]')).to_have_count(0)
    expect(page.locator(".settings-nav").get_by_role("link", name="Server admin")).to_have_count(0)
    expect(page.locator("#reg-open")).to_have_count(0)
    expect(page.locator("#ts-form")).to_have_count(0)
    assert bob.http.get(server.url + "/admin/users", headers={"X-CSRF": bob.token}).status_code == 403
    page.keyboard.press("Escape")
    page.click("#me-button")
    expect(page.locator(".memenu .menuopt", has_text="Server admin")).to_have_count(0)
    assert page.goto("/admin").status == 403


def test_settings_lead_to_the_console_and_it_leads_back(page):
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    page.locator(".settings-nav").get_by_role("link", name="Server admin").click()
    expect(page).to_have_url(re.compile(r"/admin$"))
    expect(page.locator(".admin-title")).to_have_text("Overview")
    page.locator(".admin-nav").get_by_role("link", name="People").click()
    expect(page.locator("#admin-people .person").first).to_be_visible()
    page.get_by_role("link", name="Back to Flaq").click()
    expect(page.locator("#conv-title")).to_contain_text("general")


def test_the_user_menu_also_leads_to_the_console(page):
    page.click("#me-button")
    page.locator(".memenu .menuopt", has_text="Server admin").click()
    expect(page).to_have_url(re.compile(r"/admin$"))
