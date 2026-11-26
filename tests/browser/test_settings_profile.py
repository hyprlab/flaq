"""Settings > Profile, Preferences and Devices, as a person uses them."""

import io
import re

import requests
from playwright.sync_api import expect

from .conftest import message


def profile(page):
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    page.locator('.settings-navitem[data-section="profile"]').click()
    expect(page.locator('.settings-pane[data-pane="profile"]')).to_be_visible()


def test_editing_the_profile(page):
    profile(page)
    save = page.locator("#profile-save")
    page.fill("#profile-name", "Ada Lovelace")
    page.fill("#profile-title", "Analyst")
    page.fill("#profile-handle", "@countess")
    expect(save).to_be_enabled()
    save.click()
    expect(page.locator("#toast")).to_have_text("Profile saved")
    expect(save).to_be_disabled()  # nothing left to save
    page.fill("#profile-title", "Analyst!")
    expect(save).to_be_enabled()
    page.fill("#profile-title", "Analyst")
    expect(save).to_be_disabled()
    # The sidebar follows at once, from the store.
    expect(page.locator("#user-name")).to_have_text("Ada Lovelace")
    expect(page.locator("#me-status")).to_have_text("@countess")
    expect(page.locator("#profile-handle")).to_have_value("countess")
    page.reload()  # the window comes back where it was, with what was saved
    expect(page.locator('.settings-pane[data-pane="profile"]')).to_be_visible()
    expect(page.locator("#profile-title")).to_have_value("Analyst")


def test_a_refused_change_says_why_and_keeps_the_form(page, api):
    api.register("grace@example.com", "Grace Hopper")
    profile(page)
    page.fill("#profile-handle", "grace")
    page.locator("#profile-save").click()
    expect(page.locator("#profile-error")).to_have_text("@grace is taken.")
    expect(page.locator("#profile-handle")).to_have_value("grace")
    page.fill("#profile-name", " ")
    page.fill("#profile-handle", "ada2")
    page.locator("#profile-save").click()
    expect(page.locator("#profile-error")).to_have_text("Enter your full name.")


def test_the_time_zone_starts_at_the_browsers(new_page, api):
    page = new_page(api, timezone_id="Asia/Tokyo")
    page.goto("/app")
    profile(page)
    expect(page.locator("#profile-timezone")).to_have_value("Asia/Tokyo")
    expect(page.locator("#profile-tz-hint")).to_be_visible()
    expect(page.locator("#profile-timezone option", has_text="Europe/Paris")).to_have_count(1)
    page.locator("#profile-save").click()
    expect(page.locator("#toast")).to_have_text("Profile saved")
    expect(page.locator("#profile-tz-hint")).to_be_hidden()
    assert api.get("/api/v1/me")["user"]["timezone"] == "Asia/Tokyo"


def png() -> bytes:
    from PIL import Image

    out = io.BytesIO()
    Image.new("RGB", (60, 40), (40, 120, 200)).save(out, "PNG")
    return out.getvalue()


def test_a_photo_is_uploaded_and_removed(page):
    profile(page)
    remove = page.locator("#profile-photo-remove")
    expect(remove).to_be_hidden()
    page.set_input_files("#profile-photo", {"name": "me.png", "mimeType": "image/png", "buffer": png()})
    expect(page.locator("#me-face img")).to_have_attribute("src", re.compile(r"/avatar\?v=1$"))
    expect(page.locator("#profile-av img")).to_have_attribute("src", re.compile(r"/avatar\?v=1$"))
    expect(remove).to_be_visible()
    remove.click()
    expect(page.locator("#toast")).to_have_text("Photo removed")
    expect(page.locator("#me-face img")).to_have_count(0)
    expect(remove).to_be_hidden()


def test_a_file_that_isnt_an_image_is_refused(page):
    profile(page)
    page.set_input_files("#profile-photo", {"name": "x.png", "mimeType": "image/png", "buffer": b"nope"})
    expect(page.locator("#toast")).to_have_text(re.compile("isn't an image Flaq can read"))
    expect(page.locator("#profile-av img")).to_have_count(0)


def test_compact_messages_apply_at_once(page, api):
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    page.locator('.settings-navitem[data-section="preferences"]').click()
    page.locator('input[data-pref="compact"]').check()
    expect(page.locator("body")).to_have_class(re.compile(r"\bis-compact\b"))
    expect(page.locator("#toast")).to_have_text("Preference saved")
    assert api.get("/api/v1/me")["user"]["compact"] is True
    page.locator('input[data-pref="compact"]').uncheck()
    expect(page.locator("body")).not_to_have_class(re.compile(r"\bis-compact\b"))


def test_ctrl_enter_sends_when_chosen(page, api):
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    page.locator('.settings-navitem[data-section="preferences"]').click()
    page.locator('input[name="enter_sends"][value="0"]').check()
    expect(page.locator("#toast")).to_have_text("Preference saved")
    page.keyboard.press("Escape")
    box = page.locator("#composer .composer-input")
    box.fill("first line")
    box.press("Enter")
    box.type("second line")
    expect(box).to_have_value("first line\nsecond line")
    box.press("Control+Enter")
    expect(message(page, "second line")).to_have_count(1)
    assert api.get("/api/v1/me")["user"]["enter_sends"] is False


def test_devices_are_listed_and_signed_out(page, api, server):
    for device in ("Pixel 9", "Work laptop"):
        body = {"email": "admin@example.com", "auth": api.auth_for("admin@example.com"), "device": device}
        assert requests.post(server.url + "/api/v1/auth/token", json=body).status_code == 201
    page.locator(".sidebar-foot").get_by_role("button", name="Settings").click()
    page.locator('.settings-navitem[data-section="devices"]').click()
    rows = page.locator("#device-list .device")
    expect(rows.locator(".device-name")).to_have_text(["Work laptop", "Pixel 9"])
    expect(rows.first.locator(".device-sub")).to_contain_text("Signed in")
    page.get_by_role("button", name="Sign out Pixel 9").click()
    expect(rows.locator(".device-name")).to_have_text(["Work laptop"])
    page.get_by_role("button", name="Sign out Work laptop").click()
    expect(rows).to_have_count(0)
    expect(page.locator("#devices-empty")).to_be_visible()
    assert api.get("/api/v1/auth/tokens")["tokens"] == []
