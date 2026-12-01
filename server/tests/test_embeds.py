"""Link previews: made and sealed by the sender's app, their pictures
attached like files under Embed Links (docs/ENCRYPTION.md#messages)."""

from flaq import permissions
from flaq.models import File, Role, Setting, db
from flaq.permissions import BIT

from .core_support import query, team, upload


def url(conv_id: int) -> str:
    return f"/api/v1/conversations/{conv_id}/messages"


def attached(app, message_id: int) -> set[int]:
    return {f.id for f in query(app, File, message_id=message_id)}


def test_a_previews_picture_is_attached_like_a_file(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    picture = upload(ada, "preview.png", kind="image")
    body = {**ada.sealed(general, "see https://example.com"), "embed_file_ids": [picture["id"]]}
    sent = ada.ok("POST", url(general), body, 201)["message"]
    assert attached(app, sent["id"]) == {picture["id"]}
    assert grace.call("GET", f"/files/{picture['id']}").status_code == 200
    # An edit can add the preview of a link new to the message.
    later = upload(ada, "preview2.png", kind="image")
    edit = {**ada.sealed(general, "see https://example.com/2"), "embed_file_ids": [later["id"]]}
    ada.ok("PATCH", f"/api/v1/messages/{sent['id']}", edit)
    assert attached(app, sent["id"]) == {picture["id"], later["id"]}


def test_embed_links_is_a_permission_of_its_own(app):
    ada, grace = team(app)
    general = ada.channel("general")["id"]
    everyone = ada.ok("GET", "/api/v1/roles")["roles"][-1]
    assert everyone["permissions"] & BIT["embed_links"]
    ada.ok(
        "PATCH",
        f"/api/v1/roles/{everyone['id']}",
        {"permissions": everyone["permissions"] & ~BIT["embed_links"]},
    )
    picture = upload(grace, "preview.png", kind="image")
    body = {**grace.sealed(general, "https://example.com"), "embed_file_ids": [picture["id"]]}
    assert "embed links" in grace.refused("POST", url(general), body, 403)
    grace.ok("POST", url(general), {**body, "embed_file_ids": []}, 201)


def test_a_permission_added_later_goes_to_everyone_once(app):
    with app.app_context():
        role = permissions.everyone()
        role.permissions &= ~BIT["embed_links"]
        db.session.merge(Setting(key=permissions.KNOWN, value="23"))
        db.session.commit()
        assert permissions.grant_new_defaults()
        db.session.commit()
        assert db.session.get(Role, role.id).permissions & BIT["embed_links"]
        assert not permissions.grant_new_defaults()
