/* The topbar over a conversation: its name, topic, members and pins. The
 * details dialog behind them is the "conversation:details" hook's. */
import { first } from "./hooks.js";
import { convIcon, convTitle, el, statusEmoji, dmPartner } from "./names.js";
import { conv, on, state, user } from "./store.js";

var title = document.getElementById("conv-title");
var topic = document.getElementById("conv-topic");
var members = document.getElementById("conv-members");

function topicText(c) {
  if (c.kind === "dm") {
    var u = user(dmPartner(c));
    return [statusEmoji(u), u.status && u.status.text, u.title].filter(Boolean).join(" ");
  }
  return c.topic || "";
}

export function drawHeader() {
  var c = conv(state.route.convId);
  if (!title || state.route.view !== "conversation" || !c) return;
  var label = el("span", "conv-title-text", convTitle(c));
  title.replaceChildren(convIcon(c, 22), label);
  if (c.archived) title.appendChild(el("span", "chip chip--muted", "Archived"));
  topic.textContent = topicText(c);
  topic.hidden = !topic.textContent;
  members.hidden = c.kind === "dm";
  members.querySelector(".conv-members-count").textContent = c.member_count || "";
  document.title = document.title.replace(/^(\(\d+\+?\) )?.*$/, "$1" + (c.kind === "channel" || c.kind === "private" ? "#" : "") + convTitle(c) + " — Tack");
}

function openDetails(tab) {
  first("conversation:details", state.route.convId, tab);
}

if (title) {
  title.addEventListener("click", function () { openDetails("about"); });
  members.addEventListener("click", function () { openDetails("members"); });
  document.getElementById("conv-pins").addEventListener("click", function () { openDetails("pins"); });
  on("convs", function (c) { if (c && c.id === state.route.convId) drawHeader(); });
  on("users", drawHeader);
  on("route", drawHeader);
}
