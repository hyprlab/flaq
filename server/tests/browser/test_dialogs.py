"""Dialogs: closing from the backdrop, the exit animation, and coming back
after a reload."""

import json

from playwright.sync_api import expect

from .conftest import SHORT, scroll_partway


def open_settings(page):
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    expect(page.locator("#settings-modal")).to_be_visible()


def open_channel_form(page):
    page.locator("#sb-channels").get_by_role("button", name="New channel").click()
    expect(page.locator("#channel-modal")).to_be_visible()


def test_a_backdrop_click_closes_a_modal(page):
    open_settings(page)
    page.mouse.click(15, 15)
    expect(page.locator("#settings-modal")).to_be_hidden()


def test_a_click_inside_does_not(page):
    open_settings(page)
    page.locator("#settings-section-title").click()
    box = page.locator("#settings-modal").bounding_box()
    page.mouse.click(box["x"] + 3, box["y"] + box["height"] - 3)
    expect(page.locator("#settings-modal")).to_be_visible()


def test_a_drag_from_inside_to_outside_does_not(page):
    open_settings(page)
    box = page.locator("#profile-name").bounding_box()
    page.mouse.move(box["x"] + 5, box["y"] + 5)
    page.mouse.down()
    page.mouse.move(10, 10, steps=5)
    page.mouse.up()
    expect(page.locator("#settings-modal")).to_be_visible()


def test_a_drag_from_outside_to_inside_does_not(page):
    open_settings(page)
    box = page.locator("#profile-name").bounding_box()
    page.mouse.move(10, 10)
    page.mouse.down()
    page.mouse.move(box["x"] + 5, box["y"] + 5, steps=5)
    page.mouse.up()
    expect(page.locator("#settings-modal")).to_be_visible()


# A dialog that animates out (data-exit), added before the modules run.
EXIT_DIALOG = """
new MutationObserver(function (records, observer) {
  if (!document.body) return;
  observer.disconnect();
  var d = document.createElement("dialog");
  d.id = "exit-dialog";
  d.className = "modal";
  d.setAttribute("data-exit", "");
  d.innerHTML = '<p>Leaving</p><button data-close>Done</button>';
  document.body.appendChild(d);
}).observe(document, { childList: true, subtree: true });
"""


def test_a_dialog_marked_data_exit_animates_out(page):
    page.add_init_script(EXIT_DIALOG)
    page.reload()
    page.evaluate("document.getElementById('exit-dialog').showModal()")
    page.mouse.click(15, 15)
    expect(page.locator("#exit-dialog")).to_have_class("modal is-closing")
    expect(page.locator("#exit-dialog")).to_be_hidden()
    expect(page.locator("#exit-dialog")).to_have_class("modal")


def test_with_reduced_motion_it_closes_at_once(new_page, api):
    page = new_page(api, reduced_motion="reduce")
    page.add_init_script(EXIT_DIALOG)
    page.goto("/app")
    page.evaluate("document.getElementById('exit-dialog').showModal()")
    page.locator("#exit-dialog").get_by_role("button", name="Done").click()
    assert page.evaluate("document.getElementById('exit-dialog').open") is False


def test_the_messages_behind_a_dialog_do_not_scroll(page, api):
    api.messages(60)
    page.reload()
    scroller = page.locator("#messages")
    expect(page.locator(".msg", has_text="Message 059")).to_be_visible()
    scroller.evaluate("s => s.scrollTop = s.scrollHeight - s.clientHeight - 300")
    before = scroller.evaluate("s => s.scrollTop")
    open_settings(page)
    page.mouse.move(1200, 400)
    page.mouse.wheel(0, -600)
    page.wait_for_timeout(200)
    assert scroller.evaluate("s => s.scrollTop") == before


# ———— coming back after a reload ————


def test_settings_come_back_with_their_section_and_scroll(new_page, api):
    page = new_page(api, viewport=SHORT)
    page.goto("/app")
    open_settings(page)
    page.locator('.settings-navitem[data-section="about"]').click()
    scrolled = scroll_partway(page.locator('.settings-pane[data-pane="about"]'))
    page.reload()
    expect(page.locator("#settings-modal")).to_be_visible()
    expect(page.locator("#settings-section-title")).to_have_text("About")
    page.wait_for_function(f"document.querySelector('.settings-pane.is-active').scrollTop === {scrolled}")


def test_a_draft_comes_back(page):
    open_channel_form(page)
    page.fill('#channel-modal input[name="name"]', "half-written")
    page.fill('#channel-modal input[name="purpose"]', "Some notes")
    page.reload()
    expect(page.locator("#channel-modal")).to_be_visible()
    expect(page.locator('#channel-modal input[name="name"]')).to_have_value("half-written")
    expect(page.locator('#channel-modal input[name="purpose"]')).to_have_value("Some notes")


def test_only_a_reload_brings_a_dialog_back(page, server):
    open_settings(page)
    page.goto(server.url + "/app")
    page.wait_for_timeout(300)
    expect(page.locator("#settings-modal")).to_be_hidden()


def test_a_closed_dialog_does_not_come_back(page):
    open_settings(page)
    page.keyboard.press("Escape")
    page.reload()
    page.wait_for_timeout(300)
    expect(page.locator("#settings-modal")).to_be_hidden()


EXTRA_DIALOG = """
new MutationObserver(function (records, observer) {
  if (!document.body) return;
  observer.disconnect();
  var d = document.createElement("dialog");
  d.id = "extra-dialog";
  d.className = "modal";
  d.innerHTML = '<p>Nothing to remember</p>';
  document.body.appendChild(d);
}).observe(document, { childList: true, subtree: true });
"""


def test_a_dialog_with_nothing_to_remember_comes_back(page):
    page.add_init_script(EXTRA_DIALOG)
    page.reload()
    page.evaluate("document.getElementById('extra-dialog').showModal()")
    page.reload()
    expect(page.locator("#extra-dialog")).to_be_visible()


def test_restore_off_keeps_a_dialog_from_coming_back(page):
    page.evaluate("document.getElementById('channel-modal').setAttribute('data-restore', 'off')")
    open_channel_form(page)
    page.fill('#channel-modal input[name="name"]', "anything")
    page.reload()
    page.wait_for_timeout(300)
    expect(page.locator("#channel-modal")).to_be_hidden()


PLANT = """
(function () {
  var planted = sessionStorage.getItem("test-plant");
  if (planted) {
    sessionStorage.removeItem("test-plant");
    sessionStorage.setItem("app-dialog", planted);
  }
})();
"""
MARK_OFF = """
new MutationObserver(function () {
  var d = document.getElementById("channel-modal");
  if (d) d.setAttribute("data-restore", "off");
}).observe(document, { childList: true, subtree: true });
"""


def test_restore_off_is_honored_on_the_way_back_too(page):
    """A remembered dialog marked data-restore="off" by the time the page
    loads stays closed."""
    path = page.evaluate("location.pathname")
    remembered = json.dumps({"id": "channel-modal", "path": path, "state": {"name": "x", "purpose": ""}})
    page.add_init_script(PLANT)
    page.evaluate("s => sessionStorage.setItem('test-plant', s)", remembered)
    page.reload()
    expect(page.locator("#channel-modal")).to_be_visible()  # the control: it does come back
    page.keyboard.press("Escape")
    page.add_init_script(MARK_OFF)
    page.evaluate("s => sessionStorage.setItem('test-plant', s)", remembered)
    page.reload()
    page.wait_for_timeout(300)
    expect(page.locator("#channel-modal")).to_be_hidden()
