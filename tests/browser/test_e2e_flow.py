"""End-to-end encryption as people meet it: nobody sees a key. Signing in
unlocks everything; a newcomer's history opens by itself once a teammate's
app is online; a browser that lost its keys asks for the password once."""

from playwright.sync_api import expect

from .conftest import message


def test_a_message_sent_in_the_browser_opens_for_the_other_person(page, api):
    grace = api.register("grace@example.com", "Grace Hopper")
    page.locator("#composer .composer-input").fill("@grace the plan is ready.")
    page.keyboard.press("Enter")
    # Drawn at once while sending; the server's copy replaces it.
    expect(page.locator(".msg:not(.msg--pending)", has_text="the plan is ready.")).to_be_visible()
    grace.share_keys()
    sent = grace.person.history(grace.conversation()["id"])
    assert sent[-1] == f"<@{grace.person.id}> the plan is ready."


def test_a_message_sealed_elsewhere_opens_in_the_browser(page, api):
    api.message("Sealed by another app")
    expect(message(page, "Sealed by another app")).to_be_visible()


def test_a_newcomers_history_opens_while_a_teammate_is_online(new_page, page, api):
    api.message("Said before Alan came")
    alan = api.register("alan@example.com", "Alan Turing")
    alans = new_page(alan)
    alans.goto("/")
    # Ada's page is open: her app shares the keys, and Alan's view opens by itself.
    expect(message(alans, "Said before Alan came")).to_be_visible(timeout=15000)
    assert page.url  # Ada's page stayed open throughout


def test_without_a_teammate_online_history_waits_and_says_so(new_page, api):
    api.message("Only Ada holds this key")
    alan = api.register("alan@example.com", "Alan Turing")
    alans = new_page(alan)
    alans.goto("/")
    expect(alans.locator(".msg-body.is-locked").first).to_contain_text("teammate's app is online")
    api.share_keys()  # Ada's app comes online
    expect(message(alans, "Only Ada holds this key")).to_be_visible(timeout=15000)


def test_a_browser_that_lost_its_keys_asks_for_the_password_once(page, api):
    api.message("Still here")
    page.evaluate("indexedDB.deleteDatabase('flaq-e2e')")
    page.reload()
    dialog = page.locator("#unlock-modal")
    expect(dialog).to_be_visible()
    page.fill("#unlock-password", "wrong-password")
    page.get_by_role("button", name="Unlock").click()
    expect(page.locator("#unlock-error")).to_have_text("That password isn't right.")
    page.fill("#unlock-password", "password1")
    page.get_by_role("button", name="Unlock").click()
    expect(dialog).to_be_hidden()
    expect(message(page, "Still here")).to_be_visible()


def test_a_direct_message_between_two_browsers(new_page, page, api):
    grace = api.register("grace@example.com", "Grace Hopper")
    graces = new_page(grace)
    graces.goto("/")
    page.locator("#sb-dms").get_by_role("button", name="New message").click()
    page.keyboard.type("Grace")
    page.keyboard.press("Enter")
    page.locator("dialog[open]").get_by_role("button", name="Message", exact=True).click()
    expect(page.locator("#conv-title")).to_contain_text("Grace Hopper")
    page.locator("#composer .composer-input").fill("Just between us")
    page.keyboard.press("Enter")
    expect(graces.locator("#sb-dms .sideitem", has_text="Ada")).to_be_visible()
    graces.locator("#sb-dms .sideitem", has_text="Ada").click()
    expect(message(graces, "Just between us")).to_be_visible()


def test_a_message_after_a_teammate_is_deactivated_goes_through(page, api):
    alan = api.register("alan@example.com", "Alan Turing")
    page.locator("#composer .composer-input").fill("Before Alan leaves")
    page.keyboard.press("Enter")
    expect(page.locator(".msg:not(.msg--pending)", has_text="Before Alan leaves")).to_be_visible()
    # The server now wants a key Alan won't hold; this page hasn't heard yet.
    api.post(f"/admin/users/{alan.person.id}/active", {"active": False})
    page.locator("#composer .composer-input").fill("After Alan left")
    page.keyboard.press("Enter")
    expect(page.locator(".msg:not(.msg--pending)", has_text="After Alan left")).to_be_visible()
    expect(page.locator(".msg--failed")).to_have_count(0)
    assert api.person.history(api.conversation()["id"])[-1] == "After Alan left"
