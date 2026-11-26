"""Writing and changing messages in the browser, sealed end to end: a reply
sent to the channel too, editing it from the thread, how a first message is
drawn, and slash commands."""

from playwright.sync_api import expect

from .conftest import message, open_conversation


def post(page, text, box="#composer"):
    field = page.locator(f"{box} .composer-input")
    field.fill(text)
    field.press("Enter")


def test_a_reply_also_sent_to_the_channel_is_edited_in_the_thread(page, api):
    api.message("Plans for the launch")
    message(page, "Plans for the launch").hover()
    page.get_by_role("button", name="Reply in thread").click()
    thread = page.locator("#thread-pane")
    also = thread.locator(".composer-broadcast input")
    also.check()
    post(page, "Count me in", "#thread-pane")
    expect(page.locator("#message-list .msg", has_text="Count me in")).to_be_visible()
    # Each reply asks again, as in Slack.
    expect(also).not_to_be_checked()
    thread.locator(".composer-input").press("ArrowUp")
    # The reply is in both lists; the up arrow edits the one in the thread.
    editor = thread.locator(".msg-editor-input")
    expect(editor).to_have_value("Count me in")
    expect(page.locator("#message-list .msg-editor-input")).to_have_count(0)
    editor.fill("Count me in, twice")
    editor.press("Enter")
    expect(page.locator("#message-list .msg", has_text="Count me in, twice")).to_be_visible()
    sent = api.person.history(api.conversation()["id"])
    assert sent[-1] == "Count me in, twice"


def test_a_first_message_has_one_day_divider(page):
    open_conversation(page, "random")
    post(page, "First words here")
    expect(page.locator(".msg:not(.msg--pending)", has_text="First words here")).to_be_visible()
    expect(page.locator("#message-list .day-divider")).to_have_count(1)


def test_slash_commands_in_the_app_and_on_the_server(page, api):
    post(page, "/me waves")
    expect(page.locator(".msg:not(.msg--pending) .msg-body em", has_text="waves")).to_be_visible()
    assert api.person.history(api.conversation()["id"])[-1] == "waves"
    post(page, "/status :coffee: Lunch")
    expect(page.locator(".toast", has_text="Status set.")).to_be_visible()
    # The status shows its emoji in the sidebar's foot, not the shortcode.
    expect(page.locator("#me-status")).to_have_text("☕ Lunch")
