/* The sidebar's conversations: Starred, Channels and Direct messages, bold
 * when unread, with a badge for mentions. Redrawn whole on any change: a few
 * hundred rows draw in well under a frame. Also the window title's count. */
import { render } from "./format.js";
import { convPath } from "./router.js";
import { convIcon, convTitle, el, paintPresence, statusEmoji } from "./names.js";
import { on, state, totalUnread, user } from "./store.js";

var lists = {
  starred: document.getElementById("sb-starred"),
  channels: document.getElementById("sb-channels"),
  dms: document.getElementById("sb-dms")
};

function row(c) {
  var m = c.membership, a = el("a", "sideitem");
  a.href = convPath(c.id);
  a.setAttribute("data-nav", "");
  a.setAttribute("data-conv", c.id);
  a.appendChild(convIcon(c, 20));
  a.appendChild(el("span", "sideitem-title", convTitle(c)));
  if (c.kind === "dm") {
    var status = el("span", "sideitem-status");
    status.innerHTML = render(statusEmoji(user(dmPartnerId(c))));
    a.appendChild(status);
  }
  var unread = c.unread > 0 && !m.muted;
  a.classList.toggle("is-unread", unread);
  a.classList.toggle("is-muted", m.muted);
  a.classList.toggle("is-active", state.route.convId === c.id);
  if (c.mentions > 0) a.appendChild(el("span", "count count--accent", c.mentions > 99 ? "99+" : c.mentions));
  return a;
}

function dmPartnerId(c) {
  var rest = (c.member_ids || []).filter(function (id) { return id !== state.me.id; });
  return rest.length ? rest[0] : state.me.id;
}

function byName(a, b) { return convTitle(a).localeCompare(convTitle(b)); }
function byRecent(a, b) { return (b.last_message_at || b.created_at).localeCompare(a.last_message_at || a.created_at); }

function visible(c) {
  if (!c.membership) return false;
  if (c.archived) return state.route.convId === c.id;
  return !c.membership.hidden || state.route.convId === c.id;
}

function fill(section, convs) {
  if (!section) return;
  var list = section.querySelector(".sidelist");
  list.replaceChildren.apply(list, convs.map(function (c) {
    var li = el("li");
    li.appendChild(row(c));
    return li;
  }));
  section.hidden = section === lists.starred && !convs.length;
}

export function draw() {
  var all = Array.from(state.convs.values()).filter(visible);
  var starred = all.filter(function (c) { return c.membership.starred; });
  var rest = all.filter(function (c) { return !c.membership.starred; });
  fill(lists.starred, starred.sort(byName));
  fill(lists.channels, rest.filter(function (c) { return c.kind === "channel" || c.kind === "private"; }).sort(byName));
  fill(lists.dms, rest.filter(function (c) { return c.kind === "dm" || c.kind === "group"; }).sort(byRecent).slice(0, 40));
  drawTitle();
}

export function drawTitle() {
  var n = totalUnread(), base = document.title.replace(/^\(\d+\+?\)\s/, "").replace(/^\*\s/, "");
  document.title = n ? "(" + (n > 99 ? "99+" : n) + ") " + base : base;
  var threads = 0;
  state.threadUnreads.forEach(function (v) { threads += v; });
  var badge = document.getElementById("threads-count");
  if (badge) { badge.textContent = threads; badge.hidden = !threads; }
}

function repaintPresence() {
  document.querySelectorAll("[data-presence]").forEach(function (dot) {
    paintPresence(dot, Number(dot.getAttribute("data-presence")));
  });
}

if (lists.channels) {
  draw();
  on("convs", draw);
  on("route", draw);
  on("users", draw);
  on("threads", drawTitle);
  on("presence", repaintPresence);
}
