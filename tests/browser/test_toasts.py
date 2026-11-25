"""Toasts: confirmations, errors, and where they appear."""

import json
import re

from playwright.sync_api import expect

# toast.js as the page itself has it: the import map makes it the same module.
TOAST = "(args) => import('/static/js/toast.js').then(m => m[args[0]](...args.slice(1)))"


def compact(page):
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    page.locator('.settings-navitem[data-section="preferences"]').click()
    page.locator('input[data-pref="compact"]').click()


def test_a_confirmation_appears_and_leaves(page):
    compact(page)
    toast = page.locator("#toast")
    expect(toast).to_have_text("Preference saved")
    expect(toast).to_have_attribute("role", "status")
    expect(toast).not_to_have_class(re.compile(r"toast--error"))
    expect(toast).to_be_hidden(timeout=4000)


def test_a_toast_raised_in_a_dialog_shows_inside_it(page):
    compact(page)
    expect(page.locator("#toast")).to_be_visible()
    assert page.evaluate("document.getElementById('toast').parentNode.id") == "settings-modal"


def test_a_toast_outside_dialogs_lives_in_the_body(page):
    page.evaluate(TOAST, ["toast", "Outside"])
    expect(page.locator("#toast")).to_have_text("Outside")
    assert page.evaluate("document.getElementById('toast').parentNode.tagName") == "BODY"


def test_an_error_is_red_says_what_happened_and_rolls_back(page):
    page.route(
        "**/api/v1/me",
        lambda route: route.fulfill(
            status=500,
            content_type="application/json",
            body=json.dumps({"error": "Something went wrong on the server."}),
        ),
    )
    compact(page)
    toast = page.locator("#toast")
    expect(toast).to_have_text("Something went wrong on the server.")
    expect(toast).to_have_class(re.compile(r"\btoast--error\b"))
    expect(page.locator('input[data-pref="compact"]')).not_to_be_checked()
    expect(page.locator("body")).not_to_have_class(re.compile(r"\bis-compact\b"))


def test_an_error_without_a_body_still_says_something(page):
    page.route("**/api/v1/me", lambda route: route.fulfill(status=502, body="Bad gateway"))
    compact(page)
    expect(page.locator("#toast")).to_have_text("Something went wrong.")


def test_a_new_toast_replaces_the_last(page):
    compact(page)
    expect(page.locator("#toast")).to_have_text("Preference saved")
    with page.expect_response("**/api/v1/me"):
        page.locator('input[name="enter_sends"][value="0"]').check()
    expect(page.locator("#toast")).to_have_text("Preference saved")
    page.evaluate(TOAST, ["toast", "Another"])
    expect(page.locator("#toast")).to_have_text("Another")
    expect(page.locator(".toast")).to_have_count(1)


def test_an_action_runs_from_the_toast(page):
    page.evaluate(
        "() => import('/static/js/toast.js').then(m => m.toast('Gone', 'Undo', () => { window.undone = true; }))"
    )
    page.locator("#toast").get_by_role("button", name="Undo").click()
    assert page.evaluate("window.undone") is True
    expect(page.locator("#toast")).to_be_hidden()


def test_a_toast_survives_the_reload_it_asked_for(page):
    with page.expect_navigation(wait_until="load"):
        page.evaluate(TOAST, ["reloadWith", "Made"])
    expect(page.locator("#toast")).to_have_text("Made")
    page.reload()
    page.wait_for_timeout(400)
    expect(page.locator("#toast")).to_be_hidden()
