/* Search results, drawn: the channels and people that match (first page
 * only), then the messages, each with where and when it was said and the
 * words searched for marked. A click on a message opens it in its
 * conversation (or its thread, for a reply), highlighted. */
import { markWords, marked } from "./match.js";
import { renderMessage } from "./message.js";
import { highlight } from "./messagelist.js";
import { avatar, convIcon, convLabel, el } from "./names.js";
import { convPath, go } from "./router.js";
import { conv, upsertConv } from "./store.js";
import { openDirect } from "./switcher.js";
import { dayLabel } from "./timefmt.js";

var known = new Map();   // conversations named by results, for their labels

function remember(list) {
  (list || []).forEach(function (c) { known.set(c.id, c); });
}

function convOf(id) { return conv(id) || known.get(id) || null; }

// Into a conversation the store may not know yet (a public channel not joined).
function enter(id, messageId, threadId) {
  if (!conv(id) && known.has(id)) upsertConv(known.get(id));
  go(threadId ? convPath(id, threadId) : messageId ? "/c/" + id + "/m/" + messageId : convPath(id));
}

// A reply is shown in its thread: highlight it there once the thread has drawn it.
function highlightReply(id) {
  var threadList = document.getElementById("thread-list");
  if (!threadList) return;
  var tries = 0, timer = setInterval(function () {
    if (highlight(threadList, id) || ++tries > 50) clearInterval(timer);
  }, 100);
}

export function openResult(m) {
  if (m.thread_id) {
    enter(m.conversation_id, null, m.thread_id);
    highlightReply(m.id);
  } else {
    enter(m.conversation_id, m.id);
  }
}

function section(title, nodes) {
  var box = el("section", "sr-section");
  box.appendChild(el("h2", "sr-label", title));
  var list = el("div", "sr-list");
  nodes.forEach(function (n) { list.appendChild(n); });
  box.appendChild(list);
  return box;
}

function row(face, title, query, detail, onOpen) {
  var b = el("button", "sr-row");
  b.type = "button";
  var name = el("span", "sr-row-title");
  name.appendChild(marked(title, query));
  var text = el("span", "sr-row-text");
  text.appendChild(name);
  if (detail) text.appendChild(el("span", "sr-row-detail", detail));
  b.append(face, text);
  b.addEventListener("click", onOpen);
  return b;
}

function channelRow(c, query) {
  var detail = (c.membership ? "" : "Not joined") + (c.membership || !c.purpose ? "" : " · ") + (c.purpose || "");
  return row(convIcon(c, 28), c.name, query.replace(/^#/, ""), detail, function () { enter(c.id); });
}

function personRow(u, query) {
  var detail = "@" + u.handle + (u.title ? " · " + u.title : "");
  return row(avatar(u.id, 28, true), u.display_name, query.replace(/^@/, ""), detail, function () { openDirect(u.id); });
}

function context(m) {
  var where = convLabel(convOf(m.conversation_id)) || "A conversation";
  return where + (m.thread_id ? " · reply in a thread" : "") + " · " + dayLabel(m.created_at);
}

function messageCard(m, terms) {
  var card = el("article", "sr-msg");
  card.tabIndex = 0;
  card.setAttribute("data-conv-id", m.conversation_id);
  card.setAttribute("aria-label", "Open this message in " + (convLabel(convOf(m.conversation_id)) || "its conversation"));
  var msg = renderMessage(m, { context: context(m) });
  msg.querySelectorAll(".msg-body").forEach(function (body) { markWords(body, terms); });
  card.appendChild(msg);
  card.addEventListener("click", function (e) {
    if (e.target.closest("a, button, [data-user], img, video, audio")) return;
    if (window.getSelection && String(window.getSelection())) return;   // selecting text to copy
    openResult(m);
  });
  card.addEventListener("keydown", function (e) {
    if (e.key === "Enter" && e.target === card) openResult(m);
  });
  return card;
}

export function messageCards(data) {
  remember(data.conversations);
  return data.messages.map(function (m) { return messageCard(m, data.terms || []); });
}

// The channels and people sections, for the first page.
export function others(data, query) {
  remember(data.channels);
  var out = [];
  if (data.channels.length) out.push(section("Channels", data.channels.map(function (c) { return channelRow(c, query); })));
  if (data.users.length) out.push(section("People", data.users.map(function (u) { return personRow(u, query); })));
  return out;
}

export function messagesSection(cards) {
  return section("Messages", cards);
}
