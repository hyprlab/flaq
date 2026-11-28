"""Channels, direct messages and people in the browser: making a channel,
the channel browser, the New message dialog, the details dialog and the
profile card."""

from playwright.sync_api import expect

from .conftest import message, open_conversation


def post(page, text):
    box = page.locator("#composer .composer-input")
    box.fill(text)
    box.press("Enter")


def test_create_a_channel_and_post_in_it(page):
    page.locator('#sb-channels [data-open="channel-modal"]').click()
    dialog = page.locator("#channel-modal")
    dialog.locator("input[name=name]").fill("Launch Plans")
    expect(dialog.locator("[data-name-hint]")).to_have_text("It will be #launch-plans.")
    dialog.locator("input[name=purpose]").fill("Dates and owners")
    dialog.locator("[data-create]").click()
    expect(dialog.locator("[data-people-title]")).to_have_text("Add people to #launch-plans")
    dialog.locator("[data-skip]").click()
    expect(dialog).to_be_hidden()
    expect(page.locator("#conv-title")).to_contain_text("launch-plans")
    expect(page.locator("#sb-channels .sideitem", has_text="launch-plans")).to_be_visible()
    post(page, "Kickoff is on Monday")
    expect(message(page, "Kickoff is on Monday")).to_be_visible()


def test_a_taken_name_is_refused_in_the_dialog(page):
    page.locator('#sb-channels [data-open="channel-modal"]').click()
    dialog = page.locator("#channel-modal")
    dialog.locator("input[name=name]").fill("General")
    dialog.locator("[data-create]").click()
    expect(dialog.locator('[data-step="name"] .form-error')).to_have_text(
        "There is already a channel named #general."
    )


def test_browse_and_join_a_channel(page, api):
    other = api.register("grace@example.com", "Grace Hopper")
    other.post("/api/v1/channels", {"name": "design", "purpose": "Mockups and reviews"})
    page.locator('.nav-primary [data-view="channels"]').click()
    row = page.locator(".chan", has_text="design")
    expect(row).to_contain_text("1 member")
    page.locator(".panel-search input").fill("mock")
    expect(page.locator(".chan")).to_have_count(1)
    row.get_by_role("button", name="Join").click()
    expect(row).to_contain_text("Joined")
    expect(row).to_contain_text("2 members")
    expect(page.locator("#sb-channels .sideitem", has_text="design")).to_be_visible()
    row.get_by_role("button", name="Open").click()
    expect(page.locator("#conv-title")).to_contain_text("design")


def test_open_a_dm_from_the_new_message_dialog(page, api):
    api.register("grace@example.com", "Grace Hopper")
    page.reload()
    page.locator('.sidebar-head [data-open="newdm-modal"]').click()
    dialog = page.locator("#newdm-modal")
    page.keyboard.type("grace")
    page.keyboard.press("Enter")
    expect(dialog.locator(".pchip-name")).to_have_text("Grace Hopper")
    expect(dialog.locator("[data-dm-hint]")).to_contain_text("Only you and Grace Hopper")
    page.keyboard.press("Enter")
    expect(dialog).to_be_hidden()
    expect(page.locator("#conv-title")).to_contain_text("Grace Hopper")
    expect(page.locator("#sb-dms .sideitem", has_text="Grace Hopper")).to_be_visible()


def test_the_details_dialog_edits_the_topic(page):
    page.locator("#conv-title").click()
    dialog = page.locator("#details-modal")
    row = dialog.locator(".about-row", has_text="Topic")
    row.get_by_role("button", name="Edit").click()
    row.locator("input").fill("Ship it Friday")
    row.locator("input").press("Enter")
    expect(dialog.locator(".about-row", has_text="Topic")).to_contain_text("Ship it Friday")
    expect(page.locator("#conv-topic")).to_have_text("Ship it Friday")
    dialog.locator('[data-tab="members"]').click()
    expect(dialog.locator(".members-count")).to_have_text("1 member")


def test_the_row_menu_stars_a_conversation(page):
    page.locator("#sb-channels .sideitem", has_text="random").click(button="right")
    page.get_by_role("menuitem", name="Star").click()
    expect(page.locator("#sb-starred .sideitem", has_text="random")).to_be_visible()


def test_the_profile_card_opens_and_message_works(page, api):
    grace = api.register("grace@example.com", "Grace Hopper")
    grace.message("Morning, everyone")
    page.reload()
    open_conversation(page, "general")
    message(page, "Morning, everyone").locator(".msg-author").click()
    card = page.locator(".profile-card")
    expect(card).to_contain_text("Grace Hopper")
    expect(card).to_contain_text("@grace")
    card.get_by_role("button", name="Message").click()
    expect(card).to_be_hidden()
    expect(page.locator("#conv-title")).to_contain_text("Grace Hopper")


def test_a_channel_previewed_before_joining_says_why_it_is_unreadable(page, api, new_page):
    grace = api.register("grace@example.com", "Grace Hopper")
    made = grace.post("/api/v1/channels", {"name": "design"})["conversation"]
    grace.person.send(made["id"], "Mockups are in the shared folder")
    page.goto(f"/app/c/{made['id']}")
    note = page.locator(".preview-note")
    expect(note).to_contain_text("Join #design to read its messages")
    expect(page.locator(".msg-body.is-locked")).to_have_count(0)
    graces = new_page(grace)  # a member's app online shares the keys once Ada joins
    graces.goto("/app")
    page.locator("#composer-banner").get_by_role("button", name="Join channel").click()
    expect(note).to_be_hidden()
    expect(message(page, "Mockups are in the shared folder")).to_be_visible(timeout=15000)
