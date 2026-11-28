"""Reactions from the hover drawer, seen live by someone else; the emoji
picker; and :emoji completion in the composer."""

from playwright.sync_api import expect

from .conftest import message, open_conversation


def test_reacting_from_the_drawer_shows_live_to_others(page, new_page, api):
    other = api.register("grace@example.com", "Grace Hopper")
    api.message("Shipping the release today")
    open_conversation(page, "general")
    grace = new_page(other)
    grace.goto("/app")
    open_conversation(grace, "general")

    row = message(page, "Shipping the release today")
    row.hover()
    page.locator(".reactdrawer").hover()
    page.locator(".reactdrawer-btn", has_text="👍").click()
    mine = row.locator(".reaction", has_text="👍")
    expect(mine).to_have_class("reaction is-mine")
    expect(mine.locator(".reaction-count")).to_have_text("1")

    theirs = message(grace, "Shipping the release today").locator(".reaction", has_text="👍")
    expect(theirs.locator(".reaction-count")).to_have_text("1")
    expect(theirs).not_to_have_class("reaction is-mine")
    theirs.click()
    expect(theirs.locator(".reaction-count")).to_have_text("2")
    expect(mine.locator(".reaction-count")).to_have_text("2")
    expect(mine).to_have_attribute("aria-label", "You and Grace Hopper reacted with :thumbsup:")

    mine.click()  # takes Ada's back
    expect(theirs.locator(".reaction-count")).to_have_text("1")
    expect(mine).not_to_have_class("reaction is-mine")
    expect(mine).to_have_attribute("aria-label", "Grace Hopper reacted with :thumbsup:")


def test_the_picker_searches_and_inserts_into_the_composer(page):
    open_conversation(page, "general")
    page.locator("#composer .composer-input").fill("Launch ")
    page.locator("#composer .composer-emoji").click()
    picker = page.locator(".emojipick")
    expect(picker).to_be_visible()
    expect(picker.locator(".emojipick-label").first).to_have_text("Smileys & People")

    page.keyboard.type("rocket")
    expect(picker.locator(".emojipick-label")).to_have_text("Search results")
    expect(picker.locator(".emojipick-name")).to_have_text("rocket")
    page.keyboard.press("Enter")
    expect(picker).to_have_count(0)
    expect(page.locator("#composer .composer-input")).to_have_value("Launch 🚀")

    # What was picked comes first next time.
    page.locator("#composer .composer-emoji").click()
    expect(picker.locator(".emojipick-label").first).to_have_text("Frequently used")
    expect(picker.locator(".emojipick-section").first.locator(".emojipick-cell")).to_have_text("🚀")
    page.keyboard.press("Escape")
    expect(picker).to_have_count(0)


def test_tada_completes_and_renders(page):
    open_conversation(page, "general")
    box = page.locator("#composer .composer-input")
    box.press_sequentially("Done :tad")
    option = page.locator(".ac-item", has_text=":tada:")
    expect(option).to_be_visible()
    box.press("Enter")
    expect(box).to_have_value("Done 🎉")
    box.press("Enter")
    expect(message(page, "Done").locator(".msg-body")).to_have_text("Done 🎉")

    box.fill(":tada::rocket:")
    box.press("Enter")
    expect(page.locator(".msg-body .emoji-jumbo").last).to_have_text("🎉🚀")
