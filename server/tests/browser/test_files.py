"""Files in the browser: one attached is sealed before it leaves, its
progress shows in the tray, sending waits for it, someone else sees the
preview its message carries at once and the full image in the viewer, and a
file downloads under its real name, opened from the sealed blob."""

import io
import re
from pathlib import Path

from PIL import Image
from playwright.sync_api import expect

from .conftest import message, open_conversation


def png_bytes(width=800, height=500) -> bytes:
    out = io.BytesIO()
    Image.new("RGB", (width, height), (40, 90, 200)).save(out, "PNG")
    return out.getvalue()


def test_an_attached_image_is_sealed_sent_previewed_and_opens_in_the_viewer(page, new_page, api):
    other = api.register("grace@example.com", "Grace Hopper")
    open_conversation(page, "general")
    grace = new_page(other)
    grace.goto("/app")
    open_conversation(grace, "general")

    # Hold the upload at the server's door, to see it in progress and what it carries.
    held = []
    page.route("**/api/v1/files", lambda route: held.append(route))
    image = png_bytes()
    page.locator("#composer .composer-file").set_input_files(
        files=[{"name": "harbor.png", "mimeType": "image/png", "buffer": image}]
    )
    item = page.locator("#composer .upl")
    expect(item).to_have_class(re.compile(r"\bis-uploading\b"))
    expect(item.locator(".upl-remove")).to_have_attribute("aria-label", "Cancel upload of harbor.png")

    # Sending now waits for the upload rather than dropping the file.
    page.locator("#composer .composer-input").fill("The harbor this morning")
    page.locator("#composer .composer-input").press("Enter")
    expect(page.locator("#composer")).to_have_class(re.compile(r"\bis-waiting\b"))
    page.wait_for_function("n => n > 0", arg=len(held))
    body = held[0].request.post_data_buffer
    assert b"harbor" not in body and image[:16] not in body and b"FLAQE1" in body
    assert b'name="kind"\r\n\r\nimage' in body
    held[0].continue_()

    expect(page.locator("#composer .upl")).to_have_count(0)
    mine = message(page, "The harbor this morning").locator(".att-img img")
    expect(mine).to_have_attribute("alt", "harbor.png")

    theirs = message(grace, "The harbor this morning").locator(".att-img")
    expect(theirs).to_be_visible()
    expect(theirs.locator("img")).to_have_attribute("src", re.compile(r"^data:image/"))
    box = theirs.bounding_box()
    assert abs(box["width"] / box["height"] - 800 / 500) < 0.02  # reserved from the sealed size

    theirs.click()
    viewer = grace.locator("#lightbox")
    expect(viewer).to_be_visible()
    expect(viewer.locator(".lb-name")).to_have_text("harbor.png")
    expect(viewer.locator(".lb-meta")).to_contain_text("Ada")
    grace.wait_for_function(
        "() => { var i = document.querySelector('#lightbox .lb-img');"
        " return i.src.startsWith('blob:') && i.naturalWidth === 800; }"
    )
    grace.keyboard.press("Escape")
    expect(viewer).to_be_hidden()


def test_a_file_downloads_under_its_name(page, api):
    notes = "Minutes of the harbor meeting.\n" * 3000  # several sealed chunks
    entry = api.person.upload(notes.encode(), "minutes.txt", "text/plain")
    api.message("The minutes", files=[entry])
    open_conversation(page, "general")
    card = message(page, "The minutes").locator(".att-file")
    expect(card.locator(".att-file-name")).to_have_text("minutes.txt")
    expect(card.locator(".att-file-meta")).to_have_text(re.compile(r"^TXT · \d+ KB$"))
    with page.expect_download() as download:
        card.locator(".att-file-dl").click()
    assert download.value.suggested_filename == "minutes.txt"
    assert Path(download.value.path()).read_text(encoding="utf-8") == notes


def test_a_file_over_the_limit_is_refused_before_uploading(page, api):
    api.post("/admin/instance", {"max_upload_mb": 1})
    page.reload()
    open_conversation(page, "general")
    page.locator("#composer .composer-file").set_input_files(
        files=[
            {"name": "huge.bin", "mimeType": "application/octet-stream", "buffer": b"x" * (1024 * 1024 + 1)}
        ]
    )
    expect(page.locator("#toast")).to_have_text(
        "huge.bin is 1.0 MB. Files are limited to 1 MB on this server."
    )
    expect(page.locator("#composer .upl")).to_have_count(0)


def test_the_servers_refusal_shows_in_the_tray(page, api):
    open_conversation(page, "general")
    api.post("/admin/instance", {"max_upload_mb": 1})  # lowered after the page loaded
    page.locator("#composer .composer-file").set_input_files(
        files=[
            {"name": "big.bin", "mimeType": "application/octet-stream", "buffer": b"x" * (3 * 1024 * 1024)}
        ]
    )
    item = page.locator("#composer .upl")
    expect(item).to_have_class(re.compile(r"\bis-failed\b"))
    expect(item.locator(".upl-meta")).to_have_text("Files are limited to 1 MB on this server.")
    page.locator("#composer .composer-input").fill("with the file")
    page.locator("#composer .composer-input").press("Enter")
    expect(page.locator("#toast")).to_have_text("A file didn't upload. Remove it, then send again.")
    expect(page.locator("#composer .composer-input")).to_have_value("with the file")
    item.locator(".upl-remove").click()
    expect(item).to_have_count(0)
