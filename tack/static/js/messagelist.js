/* Drawing a run of messages into a list element: day dividers, the "New"
 * line, grouping of consecutive messages, and replacing one in place. Both
 * the conversation and the thread pane draw through here. */
import { continues, renderMessage } from "./message.js";
import { el } from "./names.js";
import { dayKey, dayLabel } from "./timefmt.js";

function divider(iso) {
  var d = el("div", "day-divider");
  d.setAttribute("data-day", dayKey(iso));
  d.appendChild(el("span", "day-divider-label", dayLabel(iso)));
  return d;
}

function newLine() {
  var d = el("div", "new-divider");
  d.appendChild(el("span", null, "New"));
  return d;
}

// opts.newAfter: draw the "New" line before the first message after this id
// that someone else wrote. opts.inThread passes through to each message.
export function drawAll(list, messages, opts) {
  opts = opts || {};
  var frag = document.createDocumentFragment(), prev = null, newDrawn = false;
  messages.forEach(function (m) {
    if (!prev || dayKey(prev.created_at) !== dayKey(m.created_at)) frag.appendChild(divider(m.created_at));
    var isNew = !newDrawn && opts.newAfter !== undefined && m.id > opts.newAfter && m.user_id !== opts.me;
    if (isNew) { frag.appendChild(newLine()); newDrawn = true; }
    frag.appendChild(renderMessage(m, { continued: !isNew && continues(prev, m), inThread: opts.inThread }));
    prev = m;
  });
  list.replaceChildren(frag);
}

function lastMessageEl(list) {
  var all = list.querySelectorAll(".msg");
  return all.length ? all[all.length - 1] : null;
}

// Append one message after the last, keeping grouping and day dividers.
export function append(list, m, prev, opts) {
  var days = list.querySelectorAll(".day-divider"), lastDay = days.length && days[days.length - 1].getAttribute("data-day");
  // The day's divider may be there already, drawn for the copy shown while sending.
  if ((!prev || dayKey(prev.created_at) !== dayKey(m.created_at)) && lastDay !== dayKey(m.created_at)) {
    list.appendChild(divider(m.created_at));
  }
  var node = renderMessage(m, { continued: continues(prev, m), inThread: opts && opts.inThread });
  list.appendChild(node);
  return node;
}

export function replace(list, m, prev, opts) {
  var old = list.querySelector('.msg[data-id="' + m.id + '"]');
  if (!old) return null;
  var node = renderMessage(m, {
    continued: old.classList.contains("msg--continued") && continues(prev, m),
    inThread: opts && opts.inThread
  });
  old.replaceWith(node);
  return node;
}

export function remove(list, id) {
  var node = list.querySelector('.msg[data-id="' + id + '"]');
  if (node) node.remove();
}

export function atBottom(scroller) {
  return scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 80;
}

export function toBottom(scroller) {
  scroller.scrollTop = scroller.scrollHeight;
}

export function highlight(list, id) {
  var node = list.querySelector('.msg[data-id="' + id + '"]');
  if (!node) return false;
  node.scrollIntoView({ block: "center" });
  node.classList.add("is-highlighted");
  setTimeout(function () { node.classList.remove("is-highlighted"); }, 2600);
  return true;
}

export { lastMessageEl };
