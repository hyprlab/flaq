"""The settings window: a rail and a pane on the desktop, a list and a pane
on a phone, and opening it at a named section."""

import re

import pytest
from playwright.sync_api import expect

from .conftest import PHONE, SHORT, Api, message, scroll_partway

# What an admin sees, in order. Other features add their own rows.
SECTIONS = [
    ("profile", "Profile"),
    ("preferences", "Preferences"),
    ("notifications", "Notifications"),
    ("account", "Account"),
    ("devices", "Devices"),
    ("emoji", "Emoji"),
    ("admin", "Admin"),
    ("security", "Security"),
    ("about", "About"),
]


def open_settings(page):
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    expect(page.locator("#settings-modal")).to_be_visible()


def active(page):
    return page.locator(".settings-navitem.is-active").get_attribute("data-section")


def open_at(page, section):
    """What a "Profile" or "Preferences" link elsewhere does: a button with
    data-open and data-settings-section, or openDialog(id, section)."""
    page.evaluate(
        """section => {
          var b = document.createElement("button");
          b.setAttribute("data-open", "settings-modal");
          b.setAttribute("data-settings-section", section);
          b.id = "open-at";
          document.querySelector(".sidebar-foot").appendChild(b);
        }""",
        section,
    )
    page.evaluate("document.getElementById('open-at').click()")
    page.evaluate("document.getElementById('open-at').remove()")
    expect(page.locator("#settings-modal")).to_be_visible()


def test_every_section_on_the_desktop(page):
    open_settings(page)
    modal = page.locator("#settings-modal")
    expect(modal.locator(".settings-nav-label")).to_have_text(["Personal", "Workspace"])
    expect(modal.locator(".settings-navitem")).to_have_text([label for _, label in SECTIONS])
    expect(modal.locator(".settings-nav-foot .settings-navitem")).to_have_text("About")
    expect(modal.locator(".settings-nav-version")).to_have_text(re.compile(r"^Tack \d+\.\d+\.\d+"))
    expect(page.locator("#settings-section-title")).to_have_text("Profile")
    for section, label in SECTIONS:
        modal.locator(f'.settings-navitem[data-section="{section}"]').click()
        expect(page.locator("#settings-section-title")).to_have_text(label)
        pane = modal.locator(f'.settings-pane[data-pane="{section}"]')
        expect(pane).to_be_visible()
        expect(modal.locator(".settings-pane:visible")).to_have_count(1)
        tab = modal.locator(f'.settings-navitem[data-section="{section}"]')
        expect(tab).to_have_attribute("aria-selected", "true")
        expect(tab).to_have_attribute("tabindex", "0")
    expect(modal.locator('.settings-navitem[aria-selected="true"]')).to_have_count(1)


def test_the_window_keeps_its_size(page):
    open_settings(page)
    modal = page.locator("#settings-modal")
    sizes = set()
    for section, _ in SECTIONS:
        modal.locator(f'.settings-navitem[data-section="{section}"]').click()
        box = modal.bounding_box()
        sizes.add((round(box["width"]), round(box["height"])))
    assert len(sizes) == 1


def test_it_reopens_where_it_was_left(page):
    open_settings(page)
    page.locator('.settings-navitem[data-section="security"]').click()
    page.keyboard.press("Escape")
    expect(page.locator("#settings-modal")).to_be_hidden()
    open_settings(page)
    assert active(page) == "security"


def test_it_opens_at_a_named_section(page):
    open_at(page, "devices")
    expect(page.locator("#settings-section-title")).to_have_text("Devices")
    page.keyboard.press("Escape")
    # And from the menu under your name.
    page.locator(".sidebar-foot .user").click()
    page.get_by_role("menuitem", name="Profile").click()
    expect(page.locator("#settings-section-title")).to_have_text("Profile")


def test_arrow_keys_move_through_the_rail(page):
    open_settings(page)
    page.locator(".settings-navitem.is-active").focus()
    for key, expected in [
        ("ArrowDown", "preferences"),
        ("ArrowDown", "notifications"),
        ("End", "about"),
        ("ArrowDown", "profile"),
        ("ArrowUp", "about"),
        ("Home", "profile"),
    ]:
        page.keyboard.press(key)
        assert active(page) == expected, key
        expect(page.locator(f'.settings-navitem[data-section="{expected}"]')).to_be_focused()
    expect(page.locator("#settings-section-title")).to_have_text("Profile")


def test_a_section_keeps_its_scroll_when_chosen_again(new_page, api):
    """A quirk the refactor keeps (see the final report): the code resets the
    scroll while the pane is still hidden, which has no effect."""
    page = new_page(api, viewport=SHORT)
    page.goto("/")
    open_settings(page)
    page.locator('.settings-navitem[data-section="about"]').click()
    pane = page.locator('.settings-pane[data-pane="about"]')
    scrolled = scroll_partway(pane)
    page.locator('.settings-navitem[data-section="account"]').click()
    page.locator('.settings-navitem[data-section="about"]').click()
    assert pane.evaluate("p => p.scrollTop") == scrolled


def test_changing_the_password(page, api):
    open_at(page, "account")
    expect(page.locator(".account-meta")).to_contain_text("Signed in as admin@example.com")
    page.fill("#pw-current", "wrong-password")
    page.fill("#pw-new", "password2")
    page.fill("#pw-confirm", "password3")
    page.get_by_role("button", name="Update password").click()
    expect(page.locator("#pw-error")).to_have_text("Passwords don't match.")
    page.fill("#pw-confirm", "password2")
    page.get_by_role("button", name="Update password").click()
    expect(page.locator("#pw-error")).to_have_text("Your current password isn't right.")
    page.fill("#pw-current", "password1")
    page.get_by_role("button", name="Update password").click()
    expect(page.locator("#toast")).to_have_text("Password updated")
    expect(page.locator("#pw-error")).to_be_hidden()
    expect(page.locator("#pw-current")).to_have_value("")
    expect(page.locator("#pw-new")).to_have_value("")
    page.reload()
    expect(page.locator("#conv-title")).to_contain_text("general")  # still signed in
    expect(page.locator("#unlock-modal")).to_be_hidden()  # and the keys still open
    # The link in the hint goes to Devices.
    open_at(page, "account")
    page.locator("#settings-account").get_by_role("button", name="Devices").click()
    expect(page.locator("#settings-section-title")).to_have_text("Devices")


def test_after_a_password_change_another_browser_opens_the_same_messages(page, new_page, api, server):
    api.message("Sealed before the change")
    open_at(page, "account")
    page.fill("#pw-current", "password1")
    page.fill("#pw-new", "password2")
    page.fill("#pw-confirm", "password2")
    page.get_by_role("button", name="Update password").click()
    expect(page.locator("#toast")).to_have_text("Password updated")
    elsewhere = new_page(Api(server)._as("admin@example.com", "password2"))
    elsewhere.goto("/")
    expect(message(elsewhere, "Sealed before the change")).to_be_visible()
    expect(elsewhere.locator("#unlock-modal")).to_be_hidden()


def phone_settings(new_page, api):
    page = new_page(api, viewport=PHONE)
    page.goto("/")
    page.get_by_role("button", name="Open menu").click()
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    expect(page.locator("#settings-modal")).to_be_visible()
    return page


@pytest.mark.parametrize("section, label", [s for s in SECTIONS if s[0] in ("profile", "devices", "admin")])
def test_a_section_on_a_phone(new_page, api, section, label):
    page = phone_settings(new_page, api)
    modal = page.locator("#settings-modal")
    expect(modal.locator(".settings-nav")).to_be_visible()
    expect(modal.locator(".settings-main")).to_be_hidden()
    expect(modal.locator(".settings-navitem-chev").first).to_be_visible()
    modal.locator(f'.settings-navitem[data-section="{section}"]').click()
    expect(modal.locator(".settings-nav")).to_be_hidden()
    pane = modal.locator(f'.settings-pane[data-pane="{section}"]')
    expect(pane).to_be_visible()
    expect(page.locator("#settings-section-title")).to_have_text(label)
    box = modal.bounding_box()
    assert (box["width"], box["height"]) == (PHONE["width"], PHONE["height"])
    # Nothing in the section is wider than the phone.
    assert pane.evaluate("p => p.scrollWidth <= p.clientWidth")
    modal.get_by_role("button", name="All settings").click()
    expect(modal.locator(".settings-nav")).to_be_visible()
    expect(modal.locator(".settings-main")).to_be_hidden()


def test_escape_on_a_phone_goes_back_then_closes(new_page, api):
    page = phone_settings(new_page, api)
    modal = page.locator("#settings-modal")
    modal.locator('.settings-navitem[data-section="account"]').click()
    expect(modal.locator(".settings-main")).to_be_visible()
    page.keyboard.press("Escape")
    expect(modal.locator(".settings-nav")).to_be_visible()
    expect(modal).to_be_visible()
    expect(modal.locator('.settings-navitem[data-section="account"]')).to_be_focused()
    page.keyboard.press("Escape")
    expect(modal).to_be_hidden()


def test_a_phone_reopens_at_the_list(new_page, api):
    page = phone_settings(new_page, api)
    modal = page.locator("#settings-modal")
    modal.locator('.settings-navitem[data-section="account"]').click()
    modal.locator(".settings-head").get_by_role("button", name="Close").click()
    expect(modal).to_be_hidden()
    page.get_by_role("button", name="Open menu").click()
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    expect(modal.locator(".settings-nav")).to_be_visible()
    expect(modal.locator(".settings-main")).to_be_hidden()
    # A named section still goes straight to it.
    modal.locator(".settings-nav-close").click()
    open_at(page, "profile")
    expect(modal.locator('.settings-pane[data-pane="profile"]')).to_be_visible()


def test_arrow_keys_on_a_phone_stay_on_the_list(new_page, api):
    page = phone_settings(new_page, api)
    page.locator(".settings-navitem.is-active").focus()
    page.keyboard.press("ArrowDown")
    expect(page.locator("#settings-modal .settings-nav")).to_be_visible()
    expect(page.locator("#settings-modal .settings-main")).to_be_hidden()
    assert active(page) == "preferences"
