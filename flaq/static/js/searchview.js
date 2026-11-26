/* The search view, /search?q=...: a box with the query, filter chips, and
 * the results a page at a time. The query lives in the URL, so a reload or
 * the back button brings the same search back. */
import { api } from "./api.js";
import { provide } from "./hooks.js";
import { icon } from "./icons.js";
import { el } from "./names.js";
import { drawFilters } from "./searchfilters.js";
import { prepare, warm } from "./searchhash.js";
import { asksForSomething, mods, words } from "./searchmods.js";
import { publicChannels } from "./searchplaces.js";
import { messageCards, messagesSection, others } from "./searchresults.js";
import { appUrl } from "./router.js";
import { setSidebar } from "./sidebar.js";
import { toastError } from "./toast.js";

var TZ = (Intl.DateTimeFormat().resolvedOptions() || {}).timeZone || "";
var TIPS = [
  ["from:@", "messages from someone"], ["in:#", "messages in a channel"],
  ["has:link", "messages with a link"], ["before:", "a date, as 2026-11-01"]
];
var view = null;   // {input, filters, body, scroller, page}
var generation = 0;   // the latest search asked for; older answers are dropped

function urlQuery() {
  return new URLSearchParams(location.search).get("q") || "";
}

function header() {
  var bar = el("header", "topbar search-top");
  var menu = el("button", "iconbtn topbar-menu");
  menu.type = "button";
  menu.setAttribute("aria-label", "Open menu");
  menu.appendChild(icon("menu"));
  menu.addEventListener("click", function () { setSidebar(true); });
  var form = el("form", "search-form");
  form.setAttribute("role", "search");
  var input = el("input", "search-input");
  input.type = "search";
  input.name = "q";
  input.placeholder = "Search messages, channels and people";
  input.setAttribute("aria-label", "Search");
  input.setAttribute("enterkeyhint", "search");
  input.autocomplete = "off";
  form.append(icon("search"), input);
  form.addEventListener("submit", function (e) { e.preventDefault(); run(input.value.trim(), true); });
  bar.append(menu, form);
  return { bar: bar, input: input };
}

function tip(t) {
  var b = el("button", "search-tip");
  b.type = "button";
  b.append(el("code", null, t[0]), " " + t[1]);
  b.addEventListener("click", function () {
    var input = view.input;
    input.value = (input.value.trim() + " " + t[0]).trim();
    input.focus();
  });
  return b;
}

function emptyState(title, text, withTips) {
  var box = el("div", "search-empty");
  box.appendChild(el("p", "search-empty-title", title));
  if (text) box.appendChild(el("p", "search-empty-text", text));
  if (withTips) {
    var tips = el("div", "search-tips");
    TIPS.forEach(function (t) { tips.appendChild(tip(t)); });
    box.appendChild(tips);
  }
  return box;
}

function moreButton(q) {
  var b = el("button", "btn btn--ghost search-more", "Load more messages");
  b.type = "button";
  b.addEventListener("click", function () {
    b.disabled = true;
    b.textContent = "Loading…";
    fetchPage(q, view.page + 1).then(function (data) {
      if (!data) return;
      view.page = data.page;
      b.before.apply(b, messageCards(data));
      if (data.more) { b.disabled = false; b.textContent = "Load more messages"; } else b.remove();
    }, function (err) { b.disabled = false; b.textContent = "Load more messages"; toastError(err); });
  });
  return b;
}

// A page of messages: the words hashed here, then asked for. Null when a newer
// search has started meanwhile.
function fetchPage(q, page) {
  var asked = generation;
  return prepare(q, page, TZ).then(function (ready) {
    return asked !== generation ? null : api("/api/v1/search", ready.body).then(function (data) {
      data.terms = ready.terms;
      return asked === generation ? data : null;
    });
  });
}

// The channels and people that match go with the first page of a search
// without modifiers; the public channels are the browser's own list.
function placesFor(q) {
  return Object.keys(mods(q)).length ? Promise.resolve(null) : publicChannels();
}

function drawResults(q, data, browsable) {
  var nodes = browsable ? others(words(q).join(" "), browsable) : [], cards = messageCards(data);
  if (cards.length) {
    var messages = messagesSection(cards);
    if (data.more) messages.appendChild(moreButton(q));
    nodes.push(messages);
  } else if (nodes.length) {
    nodes.push(emptyState("No messages match “" + q + "”.", ""));
  } else {
    nodes.push(emptyState("Nothing matches “" + q + "”.",
      "Check the spelling, try fewer or shorter words, or remove a filter."));
  }
  view.body.replaceChildren.apply(view.body, nodes);
}

function idle(q) {
  if (!q) return emptyState("Search messages, files, channels and people.",
    "Every word must match the start of a word. Narrow it with these:", true);
  return emptyState("Type at least two letters of a word.", "One letter alone matches too much to be useful.");
}

// Search for q: into the URL (a new history entry when push), then the results.
function run(q, push) {
  var url = appUrl("/search" + (q ? "?q=" + encodeURIComponent(q) : ""));
  if (url !== location.pathname + location.search) history[push ? "pushState" : "replaceState"]({}, "", url);
  view.page = 0;
  generation++;
  view.input.value = q;
  drawFilters(view.filters, q, function (next) { run(next, true); });
  if (!asksForSomething(q)) { view.body.replaceChildren(idle(q)); return; }
  view.body.setAttribute("aria-busy", "true");
  view.body.classList.add("is-loading");
  Promise.all([fetchPage(q, 0), placesFor(q)]).then(function (got) {
    if (!got[0]) return;
    view.body.classList.remove("is-loading");
    view.body.removeAttribute("aria-busy");
    drawResults(q, got[0], got[1]);
    view.scroller.scrollTop = 0;
  }, function (err) {
    view.body.classList.remove("is-loading");
    view.body.replaceChildren(emptyState("Search didn’t work.", err.message || String(err)));
    toastError(err);
  });
}

function draw(root) {
  var top = header(), scroller = el("div", "search-scroll"), filters = el("div", "search-filters");
  var body = el("div", "search-body");
  filters.setAttribute("aria-label", "Filters");
  filters.setAttribute("role", "toolbar");
  scroller.append(filters, body);
  var wrap = el("div", "search-view");
  wrap.append(top.bar, scroller);
  root.replaceChildren(wrap);
  view = { input: top.input, filters: filters, body: body, scroller: scroller, page: 0 };
  var q = urlQuery();
  warm();
  run(q, false);
  if (!q) top.input.focus();
}

provide("view:search", draw);
