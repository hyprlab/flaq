"""On a phone with a touchscreen: the sidebar drawer and the settings list."""

import re

from playwright.sync_api import expect

from .conftest import PHONE


def touch_page(new_page, api):
    page = new_page(api, viewport=PHONE, has_touch=True, is_mobile=True)
    page.goto("/app")
    expect(page.locator("#conv-title")).to_contain_text("general")
    return page


def test_the_phone_sidebar_is_a_drawer(new_page, api):
    page = new_page(api, viewport=PHONE)
    page.goto("/app")
    sidebar, scrim = page.locator("#sidebar"), page.locator(".scrim")
    expect(scrim).to_be_hidden()
    page.get_by_role("button", name="Open menu").click()
    expect(sidebar).to_have_class(re.compile(r"\bis-open\b"))
    expect(scrim).to_be_visible()
    page.get_by_role("button", name="Close menu").click()
    expect(sidebar).not_to_have_class(re.compile(r"\bis-open\b"))
    expect(scrim).to_be_hidden()
    page.get_by_role("button", name="Open menu").click()
    scrim.click(position={"x": 370, "y": 400})
    expect(sidebar).not_to_have_class(re.compile(r"\bis-open\b"))
    # Opening a dialog from the drawer closes it.
    page.get_by_role("button", name="Open menu").click()
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    expect(page.locator("#settings-modal")).to_be_visible()
    expect(sidebar).not_to_have_class(re.compile(r"\bis-open\b"))


def test_settings_by_tapping(new_page, api):
    page = touch_page(new_page, api)
    page.get_by_role("button", name="Open menu").tap()
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").tap()
    modal = page.locator("#settings-modal")
    modal.locator('.settings-navitem[data-section="preferences"]').tap()
    expect(modal.locator('.settings-pane[data-pane="preferences"]')).to_be_visible()
    modal.locator(".theme-chip", has_text="Dark").tap()
    expect(page.locator("html")).to_have_attribute("data-theme", "dark")
    modal.get_by_role("button", name="All settings").tap()
    expect(modal.locator(".settings-nav")).to_be_visible()


def test_every_settings_row_is_big_enough_to_tap(new_page, api):
    page = touch_page(new_page, api)
    page.get_by_role("button", name="Open menu").tap()
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").tap()
    heights = page.locator("#settings-modal .settings-navitem").evaluate_all(
        "items => items.map(i => i.getBoundingClientRect().height)"
    )
    assert heights and min(heights) >= 40, heights
