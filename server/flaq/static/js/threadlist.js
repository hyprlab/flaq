/* Threads, /threads: the threads you follow (started, replied to, or were
 * mentioned in) with replies, newest activity first. Each shows where it
 * is, its first message, the latest replies and how many are unread; a
 * click opens it beside its conversation. */
import { get } from "./api.js";
import { provide } from "./hooks.js";
import { renderMessage, continues } from "./message.js";
import { conv } from "./store.js";
import { convLabel, el } from "./names.js";
import { convPath } from "./router.js";
import { emptyState, jumpable, loading, showing, viewShell, whileShowing } from "./viewkit.js";

var view = null;   // {shell, list}

function where(t) {
  var head = el("div", "tcard-head");
  head.appendChild(el("span", "tcard-where", convLabel(conv(t.root.conversation_id)) || "A conversation you left"));
  if (t.unread) head.appendChild(el("span", "count count--accent", t.unread + " new"));
  return head;
}

function card(t) {
  var box = el("article", "tcard" + (t.unread ? " is-unread" : ""));
  box.setAttribute("data-conv-id", t.root.conversation_id);
  box.appendChild(where(t));
  box.appendChild(renderMessage(t.root, { inThread: true }));
  var hidden = t.root.reply_count - t.replies.length;
  if (hidden > 0) box.appendChild(el("p", "tcard-more", hidden + (hidden === 1 ? " earlier reply" : " earlier replies")));
  var prev = null;
  t.replies.forEach(function (m) {
    box.appendChild(renderMessage(m, { inThread: true, continued: continues(prev, m) }));
    prev = m;
  });
  box.appendChild(el("span", "tcard-reply", "Reply…"));
  return jumpable(box, t.root, convPath(t.root.conversation_id, t.root.id));
}

function draw(threads) {
  var unread = threads.filter(function (t) { return t.unread; }).length;
  view.shell.sub.textContent = unread ? unread + " with new replies" : "";
  if (!threads.length) {
    view.list.replaceChildren(emptyState("No threads yet.",
      "Threads you start, reply to or are mentioned in show up here, with their newest replies."));
    return;
  }
  var list = el("div", "tcard-list");
  threads.forEach(function (t) { list.appendChild(card(t)); });
  view.list.replaceChildren(list);
}

function load() {
  return get("/api/v1/threads").then(function (d) {
    if (view && showing("threads")) draw(d.threads);
  }, function (err) {
    if (view) view.list.replaceChildren(emptyState("Threads couldn't be loaded.", err.message));
  });
}

function open(root) {
  var shell = viewShell(root, "Threads");
  view = { shell: shell, list: el("div", "panel-list") };
  shell.body.appendChild(view.list);
  loading(view.list, "Loading threads…");
  load();
}

provide("view:threads", open);
// A reply anywhere, or a thread read on another device.
whileShowing("threads", ["threads", "resync"], load, 500);
whileShowing("threads", ["message"], load, 500, function (d) { return !!(d && d.message && d.message.thread_id); });
