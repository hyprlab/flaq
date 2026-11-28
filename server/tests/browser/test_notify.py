"""Desktop notifications from the socket, the service worker's opening of
pushed messages, and the me menu's status."""

import json

from playwright.sync_api import expect

from .conftest import open_conversation

# The browser's Notification, replaced by one that records what it is asked
# to show, with permission already given.
FAKE_NOTIFICATION = """
(() => {
  class FakeNotification {
    constructor(title, options) { window.__shown.push({ title: title, body: options.body, tag: options.tag }); }
    close() {}
  }
  FakeNotification.permission = "granted";
  FakeNotification.requestPermission = () => Promise.resolve("granted");
  window.__shown = [];
  window.Notification = FakeNotification;
})();
"""


def ada_page(new_page, api):
    page = new_page(api)
    page.add_init_script(FAKE_NOTIFICATION)
    page.goto("/app")
    page.wait_for_selector("#conv-title .conv-title-text")
    return page


def grace(api):
    other = api.register("grace@example.com", "Grace Hopper")
    ada_id = api.get("/api/v1/me")["user"]["id"]
    dm = other.post("/api/v1/dms", {"user_ids": [ada_id]})["conversation"]
    return other, dm["id"], ada_id


def shown(page, count):
    page.wait_for_function(f"() => window.__shown.length >= {count}")
    return page.evaluate("() => window.__shown")


def test_a_direct_message_notifies(new_page, api):
    page = ada_page(new_page, api)
    other, dm, ada_id = grace(api)
    other.message(f"Are you free, <@{ada_id}>? Lunch!", conv=dm)
    [note] = shown(page, 1)
    assert note["title"] == "Grace Hopper"
    assert note["body"] == "Grace Hopper: Are you free, @Ada? Lunch!"
    assert note["tag"] == f"conversation-{dm}"


def test_no_notification_when_muted_or_looking(new_page, api):
    page = ada_page(new_page, api)
    other, dm, ada_id = grace(api)
    general = api.conversation("general")["id"]
    api.send("PATCH", f"/api/v1/conversations/{general}/membership", {"muted": True})
    open_conversation(page, "random")
    other.message("<!channel> standup in five")  # muted: only a mention by name gets through
    open_conversation(page, "Grace Hopper")
    other.message("you're reading this already", conv=dm)
    other.message(f"<@{ada_id}> one for you")
    shown(page, 1)
    page.wait_for_timeout(300)  # anything shown by mistake would be in by now
    notes = page.evaluate("() => window.__shown")
    assert [n["body"] for n in notes] == ["Grace Hopper: @Ada one for you"]
    assert notes[0]["title"] == "#general"


def test_a_locked_message_notifies_once(new_page, api):
    """Keys not here yet: @channel notifies at once with a generic line; a
    message that may name you waits until it opens, and then notifies."""
    page = ada_page(new_page, api)
    other, _, ada_id = grace(api)
    room = other.post("/api/v1/channels", {"name": "room"})["conversation"]["id"]
    other.message("before Ada came", conv=room)
    other.post(f"/api/v1/conversations/{room}/members", {"user_ids": [ada_id]})
    other.message("<!channel> fire drill at noon", conv=room)
    other.message(f"<@{ada_id}> the drill is for you too", conv=room)
    shown(page, 1)
    page.wait_for_timeout(300)
    assert [n["body"] for n in page.evaluate("() => window.__shown")] == ["Grace Hopper: New message"]
    other.share_keys()
    notes = shown(page, 2)
    page.wait_for_timeout(300)
    assert [n["body"] for n in page.evaluate("() => window.__shown")] == [
        "Grace Hopper: New message",
        "Grace Hopper: @Ada the drill is for you too",
    ]
    assert notes[1]["title"] == "#room"


def worker_with_pushes(page):
    """The page's service worker, its notifications recorded instead of
    shown (headless Chromium refuses them), and a way to push to it as a
    push service would."""
    page.evaluate("() => navigator.serviceWorker.ready")
    worker = page.context.service_workers[0]
    worker.evaluate("""() => {
      self.__shown = [];
      self.registration.showNotification = (title, o) => { self.__shown.push([o.tag, title, o.body]); };
    }""")
    cdp = page.context.new_cdp_session(page)
    regs = []
    cdp.on("ServiceWorker.workerRegistrationUpdated", lambda e: regs.extend(e["registrations"]))
    cdp.send("ServiceWorker.enable")
    page.wait_for_timeout(300)
    origin = page.evaluate("() => location.origin")

    def push(data):
        message = {"origin": origin, "registrationId": regs[0]["registrationId"], "data": json.dumps(data)}
        cdp.send("ServiceWorker.deliverPushMessage", message)

    return worker, push


def test_the_service_worker_opens_a_pushed_message(new_page, api):
    page = ada_page(new_page, api)
    other, dm, ada_id = grace(api)
    other.message("first, so the page holds the key", conv=dm)
    shown(page, 1)
    worker, push = worker_with_pushes(page)
    # As notify.py sends it, the text sealed by the reference implementation.
    sealed = other.person.sealed(dm, f"Ready, <@{ada_id}>?  `ship` it")["cipher"]
    base = {"title": "Grace Hopper", "body": "Grace Hopper: New message", "conversation_id": dm}
    base.update(sender_id=other.person.id, names={str(other.person.id): "Grace Hopper", str(ada_id): "Ada"})
    push({**base, "tag": "opened", "cipher": sealed})
    # A key this browser doesn't hold, or a cipher that doesn't open: the generic body.
    push({**base, "tag": "no key", "cipher": {**sealed, "epoch": sealed["epoch"] + 1}})
    push({**base, "tag": "tampered", "cipher": sealed, "sender_id": ada_id})
    worker.evaluate("""() => new Promise(done => {
      const poll = setInterval(() => { if (self.__shown.length >= 3) { clearInterval(poll); done(); } }, 50);
    })""")
    assert sorted(worker.evaluate("() => self.__shown")) == [
        ["no key", "Grace Hopper", "Grace Hopper: New message"],
        ["opened", "Grace Hopper", "Grace Hopper: Ready, @Ada? ship it"],
        ["tampered", "Grace Hopper", "Grace Hopper: New message"],
    ]


# A browser subscribed to push, as far as webpush.js can tell.
FAKE_SUBSCRIPTION = """
const subscription = { endpoint: "https://push.example.com/x", unsubscribe: () => Promise.resolve(true) };
navigator.serviceWorker.getRegistration = () => Promise.resolve({ pushManager: {
  getSubscription: () => Promise.resolve(subscription)
} });
"""

EPOCHS_HELD = """() => new Promise(resolve => {
  const req = indexedDB.open("flaq-e2e");
  req.onsuccess = () => {
    const count = req.result.transaction("epochs").objectStore("epochs").count();
    count.onsuccess = () => resolve(count.result);
  };
})"""


def test_signing_out_unsubscribes_clears_keys_and_leaves_once(new_page, api, server):
    page = ada_page(new_page, api)
    page.add_init_script(FAKE_SUBSCRIPTION)
    page.reload()
    other, dm, _ = grace(api)
    other.message("so the page holds a key", conv=dm)
    shown(page, 1)
    page.wait_for_function(f"({EPOCHS_HELD})().then(n => n > 0)")
    requests = []
    page.on("request", lambda r: requests.append((r.method, r.url.replace(server.url, ""))))
    page.get_by_role("button", name="Sign out").click()
    expect(page).to_have_url(server.url + "/login")
    calls = [c for c in requests if c[0] in ("POST", "DELETE")]
    assert calls == [("DELETE", "/api/v1/push/subscription"), ("POST", "/logout")]
    assert page.evaluate(EPOCHS_HELD) == 0


def test_me_menu_sets_a_status(page):
    page.click("#me-button")
    page.locator(".memenu-status").click()
    dialog = page.locator("#status-modal")
    expect(dialog).to_be_visible()
    dialog.locator(".status-preset", has_text="On the road").click()
    expect(page.locator("#status-clear")).to_have_value("30")
    dialog.locator("button[type=submit]").click()
    expect(dialog).to_be_hidden()
    expect(page.locator("#me-status")).to_have_text("🚗 On the road")
    page.click("#me-button")
    page.locator(".memenu .menuopt", has_text="Clear status").click()
    expect(page.locator("#me-status")).to_have_text("@admin")
