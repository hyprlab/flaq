"""Files: the server's side of them. The app seals a file before it uploads
it (docs/ENCRYPTION.md#files), so the server stores an opaque blob with its
size and the kind the app declared, serves it back (byte ranges included) to
whoever may read it, and forgets it with its message or when it is never
sent. Names, types and keys travel in the sealed message only."""

import io
from datetime import timedelta
from pathlib import Path

import pytest

from flaq.models import File, db

from .e2e_client import tc

FIELDS = {"id", "size", "kind", "user_id", "conversation_id", "message_id", "url", "created_at"}


def general(person) -> int:
    convs = person.ok("GET", "/api/v1/conversations")["conversations"]
    return next(c["id"] for c in convs if c["name"] == "general")


def put_blob(person, blob: bytes, kind=None, filename="sealed"):
    form = {"file": (io.BytesIO(blob), filename)}
    if kind is not None:
        form["kind"] = kind
    return person.call("POST", "/api/v1/files", None, form)


def stored(app, file_id) -> Path:
    from flaq import storage

    with app.app_context():
        return storage._path(db.session.get(File, file_id).storage_key)


def fetch(person, file_id, **headers):
    auth = {"Authorization": f"Bearer {person.call.token}"} if person.call.token else {}
    return person.call.client.get(f"/files/{file_id}", headers={**auth, **headers})


@pytest.fixture()
def grace(people):
    return people("grace@example.com", "Grace")


def test_an_upload_is_a_blob_with_a_size_and_the_declared_kind(app, ada):
    sealed = tc.seal_file(b"\x89PNG not really", tc.new_secret())
    status, data, _ = put_blob(ada, sealed, kind="image")
    assert status == 201
    made = data["file"]
    assert set(made) == FIELDS
    assert made["kind"] == "image" and made["size"] == len(sealed)
    assert made["message_id"] is None and made["conversation_id"] is None
    assert made["url"] == f"/files/{made['id']}"
    assert stored(app, made["id"]).read_bytes() == sealed
    for kind in ("video", "audio", "file"):
        assert put_blob(ada, sealed, kind=kind)[1]["file"]["kind"] == kind
    assert put_blob(ada, sealed, kind="script")[1]["file"]["kind"] == "file"
    assert put_blob(ada, sealed)[1]["file"]["kind"] == "file"


def test_a_sent_file_reaches_the_other_member_sealed(app, ada, grace):
    gen = general(ada)
    data = b"quarterly numbers " * 9000  # three chunks
    entry = ada.upload(data, "q3.csv", "text/csv")
    msg = ada.send(gen, "the numbers", files=[entry])
    assert [f["id"] for f in msg["files"]] == [entry["id"]]
    assert msg["files"][0]["conversation_id"] == gen and msg["files"][0]["message_id"] == msg["id"]
    grace.share_keys(), ada.share_keys()
    opened = grace.read(msg)["files"][0]
    assert opened["name"] == "q3.csv" and opened["mime"] == "text/csv" and opened["size"] == len(data)
    assert grace.download(opened) == data


def test_nothing_about_a_name_reaches_the_server(app, ada):
    gen = general(ada)
    entry = ada.upload(b"plans", "merger-plans.pdf", "application/pdf")
    # Even a multipart filename the app might send is not kept.
    status, data, _ = put_blob(ada, tc.seal_file(b"x", tc.new_secret()), "file", "merger-memo.pdf")
    assert status == 201 and "merger" not in str(data)
    msg = ada.send(gen, "", files=[entry])
    assert "merger" not in str(msg) and "pdf" not in str(msg["files"])
    assert set(File.__table__.columns.keys()) == {
        "id",
        "user_id",
        "conversation_id",
        "message_id",
        "size",
        "kind",
        "storage_key",
        "created_at",
        "embed",
    }
    files_dir = Path(app.config["FILES_DIR"])
    assert not any("merger" in p.name for p in files_dir.rglob("*"))
    resp = fetch(ada, entry["id"])
    assert "merger" not in str(resp.headers) and b"plans" not in resp.data


def test_the_size_limit_allows_for_the_sealing(app, ada):
    ada.ok("POST", "/admin/instance", {"max_upload_mb": 1})
    exactly = tc.seal_file(b"x" * (1024 * 1024), tc.new_secret())
    assert len(exactly) > 1024 * 1024  # 16 bytes a chunk, and a header
    assert put_blob(ada, exactly)[0] == 201
    over = tc.seal_file(b"x" * (1024 * 1024 + 64 * 1024), tc.new_secret())
    status, data, _ = put_blob(ada, over)
    assert status == 413 and data["error"] == "Files are limited to 1 MB on this server."
    with app.app_context():
        assert File.query.count() == 1
    assert len([p for p in Path(app.config["FILES_DIR"]).rglob("*") if p.is_file()]) == 1


def test_no_file_is_refused(ada):
    status, data, _ = ada.call("POST", "/api/v1/files", None, {"kind": "image"})
    assert status == 400 and data["error"] == "Choose a file to upload."


def test_range_requests(app, ada):
    blob = bytes(range(256)) * 1024  # what the server holds is opaque to it
    made = put_blob(ada, blob)[1]["file"]
    whole = fetch(ada, made["id"])
    assert whole.status_code == 200 and whole.data == blob and whole.headers["Accept-Ranges"] == "bytes"

    def ranged(spec):
        return fetch(ada, made["id"], Range=spec)

    part = ranged("bytes=65530-65545")  # across a storage block
    assert part.status_code == 206 and part.data == blob[65530:65546]
    assert part.headers["Content-Range"] == f"bytes 65530-65545/{len(blob)}"
    assert part.headers["Content-Length"] == "16"
    assert ranged("bytes=-100").data == blob[-100:]
    assert ranged("bytes=-999999999").data == blob
    assert ranged("bytes=200000-").data == blob[200000:]
    assert ranged(f"bytes=10-{len(blob) * 2}").data == blob[10:]
    past = ranged(f"bytes={len(blob)}-")
    assert past.status_code == 416 and past.headers["Content-Range"] == f"bytes */{len(blob)}"
    assert ranged("bytes=-0").status_code == 416
    assert ranged("bytes=5-2").status_code == 416
    # What isn't one simple byte range gets the whole file.
    assert ranged("bytes=0-1,5-6").status_code == 200
    assert ranged("bytes=-").status_code == 200


def test_the_blob_is_served_as_opaque_bytes(ada):
    made = put_blob(ada, b"<html><script>alert(1)</script>", kind="image")[1]["file"]
    resp = fetch(ada, made["id"])
    assert resp.mimetype == "application/octet-stream"
    assert resp.headers["Content-Disposition"] == "attachment"
    assert "sandbox" in resp.headers["Content-Security-Policy"]
    assert "default-src 'none'" in resp.headers["Content-Security-Policy"]
    assert resp.headers["X-Content-Type-Options"] == "nosniff"
    assert resp.headers["Cache-Control"].startswith("private")


def test_files_need_a_signed_in_member(app, ada, grace):
    secret = ada.ok("POST", "/api/v1/channels", {"name": "secret", "private": True})["conversation"]["id"]
    entry = ada.upload(b"the plan", "plan.txt")
    # Unsent: only the uploader can fetch it.
    assert ada.download(entry) == b"the plan"
    assert fetch(grace, entry["id"]).status_code == 404
    ada.send(secret, "", files=[entry])
    # Sent to a private channel: not for someone outside it.
    assert fetch(grace, entry["id"]).status_code == 404
    assert grace.call("GET", f"/api/v1/conversations/{secret}/files")[0] == 404
    assert app.test_client().get(f"/files/{entry['id']}").status_code in (302, 401)
    ada.ok("POST", f"/api/v1/conversations/{secret}/members", {"user_ids": [grace.id]})
    ada.share_keys()
    assert grace.download(entry) == b"the plan"
    assert fetch(grace, 999999).status_code == 404


def test_someone_elses_upload_cannot_be_attached_or_discarded(ada, grace):
    hers = grace.upload(b"hers", "hers.txt")
    status, data, _ = ada.call(
        "POST",
        f"/api/v1/conversations/{general(ada)}/messages",
        {**ada.sealed(general(ada), "x"), "file_ids": [hers["id"]]},
    )
    assert status == 400 and "gone" in data["error"]
    status, data, _ = ada.call("DELETE", f"/api/v1/files/{hers['id']}")
    assert status == 404 and data["error"] == "That file is gone."


def test_an_unsent_upload_can_be_discarded_but_a_sent_one_cannot(app, ada):
    entry = ada.upload(b"draft", "draft.txt")
    path = stored(app, entry["id"])
    ada.ok("DELETE", f"/api/v1/files/{entry['id']}")
    assert not path.exists() and fetch(ada, entry["id"]).status_code == 404
    sent = ada.upload(b"final", "final.txt")
    ada.send(general(ada), "", files=[sent])
    status, data, _ = ada.call("DELETE", f"/api/v1/files/{sent['id']}")
    assert status == 409 and "Delete the message" in data["error"]


def test_deleting_a_message_deletes_its_files(app, ada):
    entries = [ada.upload(b"one", "1.txt"), ada.upload(b"two", "2.txt")]
    paths = [stored(app, e["id"]) for e in entries]
    msg = ada.send(general(ada), "two files", files=entries)
    assert all(p.exists() for p in paths)
    ada.ok("DELETE", f"/api/v1/messages/{msg['id']}")
    assert not any(p.exists() for p in paths)
    assert all(fetch(ada, e["id"]).status_code == 404 for e in entries)
    with app.app_context():
        assert File.query.count() == 0


def test_unsent_uploads_are_pruned_after_a_day(app, ada):
    from flaq import worker
    from flaq.models import utcnow

    old, fresh, sent = (ada.upload(b"x", n) for n in ("old.txt", "fresh.txt", "sent.txt"))
    ada.send(general(ada), "", files=[sent])
    old_path = stored(app, old["id"])
    with app.app_context():
        for row in File.query.filter(File.id.in_([old["id"], sent["id"]])):
            row.created_at = utcnow() - timedelta(days=2)
        db.session.commit()
        worker._work()
        db.session.commit()
        assert sorted(f.id for f in File.query) == sorted([fresh["id"], sent["id"]])
    assert not old_path.exists()


def test_the_files_list_is_the_messages_that_carry_files(ada):
    gen = general(ada)
    ada.send(gen, "no files here")
    sent = [ada.send(gen, f"file {n}", files=[ada.upload(b"x", f"{n}.txt")]) for n in range(3)]
    first = ada.ok("GET", f"/api/v1/conversations/{gen}/files?limit=2")
    assert [m["id"] for m in first["messages"]] == [sent[2]["id"], sent[1]["id"]] and first["more"] is True
    assert ada.read(first["messages"][0])["files"][0]["name"] == "2.txt"
    rest = ada.ok("GET", f"/api/v1/conversations/{gen}/files?limit=2&before={sent[1]['id']}")
    assert [m["id"] for m in rest["messages"]] == [sent[0]["id"]] and rest["more"] is False
    ada.ok("DELETE", f"/api/v1/messages/{sent[2]['id']}")
    left = ada.ok("GET", f"/api/v1/conversations/{gen}/files")["messages"]
    assert [m["id"] for m in left] == [sent[1]["id"], sent[0]["id"]]
