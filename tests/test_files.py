"""Files: uploading, the size limit, serving with Range and the right
headers, who may read what, previews, pruning, and encryption at rest."""

import io
from datetime import timedelta
from pathlib import Path

import pytest
from PIL import Image

from tack.models import File, db

from .core_support import team, upload


def png(width=64, height=48, color=(200, 40, 80)) -> bytes:
    out = io.BytesIO()
    Image.new("RGB", (width, height), color).save(out, "PNG")
    return out.getvalue()


def send(person, conv_id, f, text="here"):
    return person.say(conv_id, text, file_ids=[f["id"]])


def stored(app, file_id, suffix="") -> Path:
    from tack import storage

    with app.app_context():
        return storage._path(db.session.get(File, file_id).storage_key, suffix)


@pytest.fixture()
def pair(app):
    return team(app, 2)


def test_upload_returns_an_unsent_file_that_attaches(app, pair):
    ada, _ = pair
    f = upload(ada, "report.pdf", b"%PDF-1.4 hello")
    assert f["name"] == "report.pdf" and f["mime"] == "application/pdf" and f["kind"] == "file"
    assert f["size"] == 14 and f["message_id"] is None and f["conversation_id"] is None
    general = ada.channel("general")["id"]
    msg = send(ada, general, f)
    assert [x["id"] for x in msg["files"]] == [f["id"]]
    listed = ada.ok("GET", f"/api/v1/conversations/{general}/files")
    assert [x["id"] for x in listed["files"]] == [f["id"]] and listed["more"] is False


def test_the_admin_upload_limit_refuses_larger_files(app, pair):
    ada, _ = pair
    ada.ok("POST", "/admin/instance", {"max_upload_mb": 1})
    big = b"x" * (1024 * 1024 + 1)
    resp = ada.call("POST", "/api/v1/files", data={"file": (io.BytesIO(big), "big.bin")})
    assert resp.status_code == 413
    assert resp.get_json()["error"] == "Files are limited to 1 MB on this server."
    with app.app_context():
        assert File.query.count() == 0
        assert not any(p.is_file() for p in Path(app.config["FILES_DIR"]).rglob("*"))
    assert upload(ada, "fits.bin", b"x" * (1024 * 1024))["size"] == 1024 * 1024


def test_no_file_is_refused(app, pair):
    ada, _ = pair
    assert ada.refused("POST", "/api/v1/files", status=400) == "Choose a file to upload."


def test_range_requests(app, pair):
    ada, _ = pair
    data = bytes(range(256)) * 1024  # 256 KiB: several storage chunks
    f = upload(ada, "data.bin", data)
    whole = ada.client.get(f["url"])
    assert whole.status_code == 200 and whole.data == data and whole.headers["Accept-Ranges"] == "bytes"

    def ranged(spec):
        return ada.client.get(f["url"], headers={"Range": spec})

    part = ranged("bytes=65530-65545")  # across a chunk boundary
    assert part.status_code == 206 and part.data == data[65530:65546]
    assert part.headers["Content-Range"] == f"bytes 65530-65545/{len(data)}"
    assert part.headers["Content-Length"] == "16"
    assert ranged("bytes=-100").data == data[-100:]
    assert ranged("bytes=-999999999").data == data
    assert ranged("bytes=200000-").data == data[200000:]
    assert ranged(f"bytes=10-{len(data) * 2}").data == data[10:]
    past = ranged(f"bytes={len(data)}-")
    assert past.status_code == 416 and past.headers["Content-Range"] == f"bytes */{len(data)}"
    assert ranged("bytes=-0").status_code == 416
    assert ranged("bytes=5-2").status_code == 416
    # What isn't one simple byte range gets the whole file.
    assert ranged("bytes=0-1,5-6").status_code == 200
    assert ranged("bytes=-").status_code == 200


def test_a_private_channels_file_is_for_its_members(app, pair):
    ada, grace = pair
    secret = ada.ok("POST", "/api/v1/channels", {"name": "secret", "private": True})["conversation"]["id"]
    f = upload(ada, "plan.txt", b"the plan")
    # Unsent: only the uploader can read it.
    assert ada.client.get(f["url"]).data == b"the plan"
    assert grace.client.get(f["url"]).status_code == 404
    send(ada, secret, f)
    assert grace.client.get(f["url"]).status_code == 404
    assert grace.call("GET", f"/api/v1/conversations/{secret}/files").status_code == 404
    ada.ok("POST", f"/api/v1/conversations/{secret}/members", {"user_ids": [grace.id]})
    assert grace.client.get(f["url"]).data == b"the plan"


def test_someone_elses_upload_cannot_be_attached_or_discarded(app, pair):
    ada, grace = pair
    f = upload(grace, "hers.txt", b"hers")
    general = ada.channel("general")["id"]
    error = ada.refused(
        "POST", f"/api/v1/conversations/{general}/messages", {"text": "x", "file_ids": [f["id"]]}
    )
    assert "gone" in error
    assert ada.refused("DELETE", f"/api/v1/files/{f['id']}", status=404) == "That file is gone."


def test_an_unsent_upload_can_be_discarded_but_a_sent_one_cannot(app, pair):
    ada, _ = pair
    f = upload(ada)
    path = stored(app, f["id"])
    ada.ok("DELETE", f"/api/v1/files/{f['id']}")
    assert not path.exists() and ada.client.get(f["url"]).status_code == 404
    sent = upload(ada)
    send(ada, ada.channel("general")["id"], sent)
    assert "Delete the message" in ada.refused("DELETE", f"/api/v1/files/{sent['id']}", status=409)


def test_images_get_their_size_and_a_preview(app, pair):
    ada, _ = pair
    f = upload(ada, "photo.png", png(1600, 900))
    assert f["kind"] == "image" and (f["width"], f["height"]) == (1600, 900)
    thumb = ada.client.get(f["thumb_url"])
    assert thumb.status_code == 200 and thumb.mimetype == "image/webp"
    preview = Image.open(io.BytesIO(thumb.data))
    assert max(preview.size) == 720 and preview.size[0] > preview.size[1]


def test_an_animated_gif_keeps_no_preview(app, pair):
    ada, _ = pair
    frames = [Image.new("RGB", (40, 30), (n * 40, 0, 0)) for n in range(3)]
    out = io.BytesIO()
    frames[0].save(out, "GIF", save_all=True, append_images=frames[1:], duration=50, loop=0)
    f = upload(ada, "moving.gif", out.getvalue())
    assert f["kind"] == "image" and f["thumb_url"] is None and (f["width"], f["height"]) == (40, 30)


def test_something_named_like_an_image_that_isnt_is_a_plain_file(app, pair):
    ada, _ = pair
    f = upload(ada, "fake.png", b"<html><script>alert(1)</script>")
    assert f["kind"] == "file" and f["thumb_url"] is None


def test_unsent_uploads_are_pruned_after_a_day(app, pair):
    from tack import worker
    from tack.models import utcnow

    ada, _ = pair
    old, fresh, sent = upload(ada, "old.txt"), upload(ada, "fresh.txt"), upload(ada, "sent.txt")
    send(ada, ada.channel("general")["id"], sent)
    old_path = stored(app, old["id"])
    with app.app_context():
        for row in File.query.filter(File.id.in_([old["id"], sent["id"]])):
            row.created_at = utcnow() - timedelta(days=2)
        db.session.commit()
        worker._work()
        db.session.commit()
        assert sorted(f.id for f in File.query) == sorted([fresh["id"], sent["id"]])
    assert not old_path.exists()


def test_deleting_a_message_deletes_its_files_from_disk(app, pair):
    ada, _ = pair
    f = upload(ada, "photo.png", png())
    paths = [stored(app, f["id"]), stored(app, f["id"], ".thumb")]
    assert all(p.exists() for p in paths)
    msg = send(ada, ada.channel("general")["id"], f)
    ada.ok("DELETE", f"/api/v1/messages/{msg['id']}")
    assert not any(p.exists() for p in paths)
    assert ada.client.get(f["url"]).status_code == 404


@pytest.mark.parametrize(
    "raw, clean",
    [
        ("../../etc/passwd", "passwd"),
        ("C:\\Users\\ada\\report.pdf", "report.pdf"),
        ("bad\x00name\n.txt", "bad_name_.txt"),
        ("gnp\u202eexe.png", "gnp_exe.png"),
        ("..", "file"),
        ("  ", "file"),
        ("", "file"),
        ("a" * 300 + ".txt", "a" * 196 + ".txt"),
    ],
)
def test_filenames_are_cleaned(raw, clean):
    from tack.files import clean_filename

    assert clean_filename(raw) == clean


def test_disposition_and_the_sandbox_policy(app, pair):
    ada, _ = pair
    image = upload(ada, "photo.png", png())
    page = upload(ada, "page.html", b"<h1>hi</h1>")
    shown = ada.client.get(image["url"])
    assert shown.headers["Content-Disposition"] == "inline; filename*=UTF-8''photo.png"
    saved = ada.client.get(image["url"] + "?download=1")
    assert saved.headers["Content-Disposition"].startswith("attachment;")
    html = ada.client.get(page["url"])
    assert html.headers["Content-Disposition"] == "attachment; filename*=UTF-8''page.html"
    for resp in (shown, html):
        assert "sandbox" in resp.headers["Content-Security-Policy"]
        assert "default-src 'none'" in resp.headers["Content-Security-Policy"]
        assert resp.headers["X-Content-Type-Options"] == "nosniff"
    spaced = upload(ada, "my report €.txt", b"x")
    disposition = ada.client.get(spaced["url"]).headers["Content-Disposition"]
    assert disposition == "inline; filename*=UTF-8''my%20report%20%E2%82%AC.txt"


def test_bytes_on_disk_are_ciphertext_and_tampering_is_caught(app, pair):
    from cryptography.exceptions import InvalidTag

    from tack import storage

    ada, _ = pair
    data = b"top secret contents " * 5000  # two chunks
    f = upload(ada, "secret.txt", data)
    path = stored(app, f["id"])
    raw = path.read_bytes()
    assert raw.startswith(storage.MAGIC) and b"top secret" not in raw
    flipped = bytearray(raw)
    flipped[storage.HEADER + 10] ^= 1
    path.write_bytes(bytes(flipped))
    with app.app_context():
        key = db.session.get(File, f["id"]).storage_key
        with pytest.raises(InvalidTag):
            storage.read_all(key, len(data))


def test_a_cut_short_file_fails_to_decrypt(app):
    from cryptography.exceptions import InvalidTag

    from tack import storage

    data = b"y" * (storage.CHUNK * 2 + 10)
    with app.app_context():
        storage.write_bytes(data, "ab" * 16)
        assert storage.read_all("ab" * 16, len(data)) == data
        path = storage._path("ab" * 16)
        path.write_bytes(path.read_bytes()[: storage.HEADER + 2 * (storage.CHUNK + storage.TAG)])
        with pytest.raises(InvalidTag):
            storage.read_all("ab" * 16, storage.CHUNK * 2)


def test_the_files_list_pages_back(app, pair):
    ada, _ = pair
    general = ada.channel("general")["id"]
    ids = [send(ada, general, upload(ada, f"{n}.txt"))["files"][0]["id"] for n in range(3)]
    first = ada.ok("GET", f"/api/v1/conversations/{general}/files?limit=2")
    assert [f["id"] for f in first["files"]] == ids[:0:-1] and first["more"] is True
    rest = ada.ok("GET", f"/api/v1/conversations/{general}/files?limit=2&before={ids[1]}")
    assert [f["id"] for f in rest["files"]] == [ids[0]] and rest["more"] is False
