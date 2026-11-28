"""Trusting keys without jargon (docs/ENCRYPTION.md#trusting-keys): the
security code from a profile, pinning what this browser has seen, the quiet
notice after a password reset, the warning when known keys change, and the
dialog that unlocks a browser that lost its keys."""

import re

from playwright.sync_api import expect

from .conftest import Api, message, tc

PIN_GRACE_V1 = """id => new Promise(done => {
  const open = indexedDB.open('flaq-e2e');
  open.onsuccess = () => {
    const tx = open.result.transaction('pins', 'readwrite'), store = tx.objectStore('pins');
    const get = store.get(String(id));
    get.onsuccess = () => { get.result.versions['1'].public_key = 'AAAA'; store.put(get.result, String(id)); };
    tx.oncomplete = () => done();
  };
})"""


def safety_code(a, b) -> list[str]:
    """The twelve groups, from the reference implementation, for two Persons."""
    return tc.safety_code(*((p.id, p.identity.public_key, p.identity.signing_key) for p in (a, b)))


def open_code(page, text):
    """The security code with whoever wrote the message with this text."""
    message(page, text).locator("[data-user]").first.click()
    page.locator(".profile-card .profile-safety").click()
    expect(page.locator("#safety-modal")).to_be_visible()
    expect(page.locator("#safety-code li")).to_have_count(12)
    return page.locator("#safety-code li").all_inner_texts()


def direct(api, other) -> int:
    return api.post("/api/v1/dms", {"user_ids": [other.person.id]})["conversation"]["id"]


def test_both_people_see_the_same_code(page, new_page, api):
    grace = api.register("grace@example.com", "Grace Hopper")
    grace.message("Hello from Grace")
    api.message("Hello from Ada")
    expected = safety_code(api.person, grace.person)
    assert open_code(page, "Hello from Grace") == expected
    expect(page.locator("#safety-text")).to_have_text(
        "Compare this with Grace in person or on a call. "
        "If they match, your messages can only be read by the two of you."
    )
    graces = new_page(grace)
    graces.goto("/app")
    assert open_code(graces, "Hello from Ada") == expected


def test_marking_as_verified_is_remembered_here(page, api):
    grace = api.register("grace@example.com", "Grace Hopper")
    grace.message("Hello from Grace")
    open_code(page, "Hello from Grace")
    page.get_by_role("button", name="Mark as verified").click()
    expect(page.locator("#safety-state")).to_have_text("Verified")
    expect(page.get_by_role("button", name="Clear verification")).to_be_visible()
    page.reload()
    message(page, "Hello from Grace").locator("[data-user]").first.click()
    expect(page.locator(".profile-card .profile-safety")).to_contain_text("Verified")
    page.locator(".profile-card .profile-safety").click()
    page.get_by_role("button", name="Clear verification").click()
    expect(page.get_by_role("button", name="Mark as verified")).to_be_visible()


def test_a_password_reset_leaves_a_quiet_notice_and_lapses_verification(page, api, server):
    grace = api.register("grace@example.com", "Grace Hopper")
    dm = direct(api, grace)
    grace.message("Before the reset", conv=dm)
    page.goto(f"/app/c/{dm}")
    open_code(page, "Before the reset")
    page.get_by_role("button", name="Mark as verified").click()
    expect(page.locator("#safety-state")).to_be_visible()
    page.keyboard.press("Escape")
    expect(page.locator(".trust-notice")).to_have_count(0)

    api.post(
        f"/admin/users/{grace.person.id}/password", {"auth": api.auth_for("grace@example.com", "password9")}
    )
    Api(server).login("grace@example.com", "password9")  # her next sign-in makes a new identity
    notice = page.locator(".trust-notice")
    expect(notice).to_have_text(
        re.compile("Grace's security code changed, usually because their password was reset.")
    )
    expect(notice).not_to_have_class(re.compile("trust-notice--warn"))
    notice.get_by_role("button", name="View code").click()
    expect(page.locator("#safety-note")).to_contain_text("security code changed")
    expect(page.get_by_role("button", name="Mark as verified")).to_be_visible()  # no longer verified
    page.keyboard.press("Escape")
    notice.get_by_role("button", name="Dismiss").click()
    expect(notice).to_have_count(0)
    page.reload()
    expect(message(page, "Before the reset")).to_be_visible()
    expect(page.locator(".trust-notice")).to_have_count(0)


def test_known_keys_that_change_bring_a_warning_until_compared(page, api):
    grace = api.register("grace@example.com", "Grace Hopper")
    dm = direct(api, grace)
    grace.message("Pinned now", conv=dm)
    page.goto(f"/app/c/{dm}")
    expect(message(page, "Pinned now")).to_be_visible()
    # What a substituted key looks like from here: a version already seen, now different.
    page.evaluate(PIN_GRACE_V1, grace.person.id)
    page.reload()
    warning = page.locator(".trust-notice--warn")
    expect(warning).to_contain_text("Grace's keys aren't the ones this browser saw before.")
    expect(warning.get_by_role("button", name="Dismiss")).to_have_count(0)  # not something to wave away
    warning.get_by_role("button", name="Compare codes").click()
    expect(page.locator("#safety-alert")).to_contain_text("can mean someone is trying to read your messages")
    page.get_by_role("button", name="Mark as verified").click()
    expect(page.locator("#safety-alert")).to_be_hidden()
    page.keyboard.press("Escape")
    expect(page.locator(".trust-notice")).to_have_count(0)
    page.reload()
    expect(message(page, "Pinned now")).to_be_visible()
    expect(page.locator(".trust-notice")).to_have_count(0)


def test_someone_who_never_signed_in_has_no_code_yet(page, api):
    api.post(
        "/admin/users",
        {"username": "bob@example.com", "auth": api.auth_for("bob@example.com"), "name": "Bob"},
    )
    bob = next(u for u in api.get("/admin/users")["users"] if u["name"] == "Bob")
    page.evaluate(
        "id => import('/static/js/e2e-safety.js').then(m => m.openSafety(id))",
        bob["id"],
    )
    expect(page.locator("#safety-note")).to_contain_text("Bob hasn't signed in since their account was made")
    expect(page.locator("#safety-code li")).to_have_count(0)
    expect(page.get_by_role("button", name="Mark as verified")).to_be_hidden()


# ———— unlocking ————


def test_the_unlock_dialog_stays_until_unlocked_and_offers_a_way_out(page, server):
    page.evaluate("indexedDB.deleteDatabase('flaq-e2e')")
    page.reload()
    dialog = page.locator("#unlock-modal")
    expect(dialog).to_be_visible()
    expect(page.locator("#unlock-password")).to_be_focused()
    expect(dialog).to_contain_text("Enter the password for admin@example.com")
    page.keyboard.press("Escape")
    expect(dialog).to_be_visible()
    dialog.get_by_role("button", name="Sign out").click()
    expect(page).to_have_url(server.url + "/login")
