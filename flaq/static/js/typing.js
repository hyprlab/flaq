/* "Ana is typing…" under the conversation and the thread, from the socket's
 * typing events, each forgotten after a few seconds without another. */
import { el } from "./names.js";
import { on, state, user } from "./store.js";

var SHOW_MS = 6000;
var typists = new Map();   // "conv:thread" -> Map(userId -> timeout)

function key(convId, threadId) { return convId + ":" + (threadId || ""); }

function sentence(ids) {
  var names = ids.map(function (id) { return user(id).display_name; });
  if (names.length === 1) return names[0] + " is typing…";
  if (names.length === 2) return names[0] + " and " + names[1] + " are typing…";
  return "Several people are typing…";
}

function paint(box, k) {
  if (!box) return;
  var ids = Array.from((typists.get(k) || new Map()).keys());
  box.replaceChildren();
  if (ids.length) {
    var dots = el("span", "typing-dots");
    dots.append(el("i"), el("i"), el("i"));
    box.append(dots, el("span", null, sentence(ids)));
  }
}

export function drawTyping() {
  var r = state.route;
  paint(document.getElementById("typing"), key(r.convId, null));
  paint(document.getElementById("thread-typing"), key(r.convId, r.threadId));
}

function forget(k, userId) {
  var map = typists.get(k);
  if (map) map.delete(userId);
  drawTyping();
}

on("typing", function (d) {
  var k = key(d.conversation_id, d.thread_id);
  if (!typists.has(k)) typists.set(k, new Map());
  var map = typists.get(k);
  clearTimeout(map.get(d.user_id));
  map.set(d.user_id, setTimeout(function () { forget(k, d.user_id); }, SHOW_MS));
  drawTyping();
});

// A message from someone ends their typing there.
on("message", function (d) {
  if (d.kind !== "new") return;
  var k = key(d.message.conversation_id, d.message.thread_id && !d.message.broadcast ? d.message.thread_id : null);
  var map = typists.get(k);
  if (map && map.has(d.message.user_id)) { clearTimeout(map.get(d.message.user_id)); forget(k, d.message.user_id); }
});
on("route", drawTyping);
