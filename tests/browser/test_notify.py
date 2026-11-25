"""Desktop notifications from the socket, and the me menu's status."""

from playwright.sync_api import expect

from .conftest import open_conversation

# The browser's Notification, replaced by one that records what it is asked
# to show, with permission already given.
FAKE_NOTIFICATION = """
(() => {
  class FakeNotification {
    constructor(title, options) { window.__shown.push({ title: title, body: options.body, tag: options.tag }); }
    close() {}
  }
  FakeNotification.permission = "granted";
  FakeNotification.requestPermission = () => Promise.resolve("granted");
  window.__shown = [];
  window.Notification = FakeNotification;
})();
"""


def ada_page(new_page, api):
    page = new_page(api)
    page.add_init_script(FAKE_NOTIFICATION)
    page.goto("/")
    page.wait_for_selector("#conv-title .conv-title-text")
    return page


def grace(api):
    other = api.register("grace@example.com", "Grace Hopper")
    ada_id = api.get("/api/v1/me")["user"]["id"]
    dm = other.post("/api/v1/dms", {"user_ids": [ada_id]})["conversation"]
    return other, dm["id"], ada_id


def shown(page, count):
    page.wait_for_function(f"() => window.__shown.length >= {count}")
    return page.evaluate("() => window.__shown")


def test_a_direct_message_notifies(new_page, api):
    page = ada_page(new_page, api)
    other, dm, ada_id = grace(api)
    other.post(f"/api/v1/conversations/{dm}/messages", {"text": f"Are you free, <@{ada_id}>? Lunch!"})
    [note] = shown(page, 1)
    assert note["title"] == "Grace Hopper"
    assert note["body"] == "Grace Hopper: Are you free, @Ada? Lunch!"
    assert note["tag"] == f"conversation-{dm}"


def test_no_notification_when_muted_or_looking(new_page, api):
    page = ada_page(new_page, api)
    other, dm, ada_id = grace(api)
    general = api.conversation("general")["id"]
    api.send("PATCH", f"/api/v1/conversations/{general}/membership", {"muted": True})
    open_conversation(page, "random")
    other.message("<!channel> standup in five")  # muted: only a mention by name gets through
    open_conversation(page, "Grace Hopper")
    other.post(f"/api/v1/conversations/{dm}/messages", {"text": "you're reading this already"})
    other.message(f"<@{ada_id}> one for you")
    shown(page, 1)
    page.wait_for_timeout(300)  # anything shown by mistake would be in by now
    notes = page.evaluate("() => window.__shown")
    assert [n["body"] for n in notes] == ["Grace Hopper: @Ada one for you"]
    assert notes[0]["title"] == "#general"


def test_me_menu_sets_a_status(page):
    page.click("#me-button")
    page.locator(".memenu-status").click()
    dialog = page.locator("#status-modal")
    expect(dialog).to_be_visible()
    dialog.locator(".status-preset", has_text="Commuting").click()
    expect(page.locator("#status-clear")).to_have_value("30")
    dialog.locator("button[type=submit]").click()
    expect(dialog).to_be_hidden()
    expect(page.locator("#me-status")).to_have_text("🚌 Commuting")
    page.click("#me-button")
    page.locator(".memenu .menuopt", has_text="Clear status").click()
    expect(page.locator("#me-status")).to_have_text("@admin")
