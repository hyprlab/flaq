"""Search in the browser: the quick switcher, the search view, and the
keyboard shortcuts that move between conversations. The words searched for
are hashed in the page; only the hashes reach the server."""

import re

from playwright.sync_api import expect


def test_quick_switcher_jumps_to_a_conversation(page, api):
    random = api.conversation("random")
    page.keyboard.press("Control+k")
    expect(page.locator("#switcher")).to_be_visible()
    page.keyboard.type("rand")
    expect(page.locator("#switcher .palette-item.is-active")).to_contain_text("random")
    page.keyboard.press("Enter")
    expect(page.locator("#switcher")).to_be_hidden()
    expect(page.locator("#conv-title")).to_contain_text("random")
    assert page.url.endswith(f"/c/{random['id']}")


def test_search_finds_a_message_and_opens_it_highlighted(page, api):
    api.messages(40, "Filler")
    wanted = api.message("The walrus migration starts on Thursday")
    api.messages(40, "More filler")
    sent = []
    page.on("request", lambda r: sent.append(r.post_data) if r.url.endswith("/api/v1/search") else None)
    page.keyboard.press("Control+k")
    page.keyboard.type("walrus")
    expect(page.locator("#switcher .palette-item.is-active")).to_contain_text("Search messages for")
    page.keyboard.press("Enter")
    expect(page).to_have_url(re.compile(r"/search\?q=walrus$"))
    hit = page.locator(".sr-msg", has_text="walrus migration")
    expect(hit).to_have_count(1)
    expect(hit.locator("mark")).to_have_text("walrus")
    assert sent and not any("walrus" in body for body in sent)
    hit.locator(".msg-body").click()
    expect(page).to_have_url(re.compile(rf"/c/\d+/m/{wanted['id']}$"))
    expect(page.locator("#message-list .msg", has_text="walrus migration")).to_have_class(
        re.compile("is-highlighted")
    )
    # Back returns to the same search.
    page.go_back()
    expect(page.locator(".search-input")).to_have_value("walrus")
    expect(page.locator(".sr-msg")).to_have_count(1)


def test_alt_arrows_move_between_conversations(page):
    expect(page.locator("#conv-title")).to_contain_text("general")
    page.keyboard.press("Alt+ArrowDown")
    expect(page.locator("#conv-title")).to_contain_text("random")
    page.keyboard.press("Alt+ArrowUp")
    expect(page.locator("#conv-title")).to_contain_text("general")
    page.keyboard.press("Control+/")
    expect(page.locator("#shortcuts-modal")).to_contain_text("Next unread conversation")


def test_people_and_channels_are_matched_in_the_page(page, api):
    api.register("grace@example.com", "Grace Hopper")
    api.post("/api/v1/channels", {"name": "grace-notes"})
    page.reload()
    page.goto(page.url.split("/c/")[0] + "/search?q=grace")
    expect(page.locator(".sr-section", has_text="People")).to_contain_text("Grace Hopper")
    expect(page.locator(".sr-section", has_text="Channels")).to_contain_text("grace-notes")
    page.locator(".sf-chip", has_text="Links").click()
    expect(page).to_have_url(re.compile(r"q=grace(\+|%20)has%3Alink$"))
    expect(page.locator(".search-empty")).to_contain_text("Nothing matches")
