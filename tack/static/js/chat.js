/* Wiring the conversation screen together: its composer, the banner that
 * replaces the composer when you can't post, and the clicks every message
 * list shares (a name opens a profile, a thread summary opens the thread). */
import { api } from "./api.js";
import { attach } from "./autocomplete.js";
import { Composer, placeholderFor } from "./composer.js";
import { failPending, showPending } from "./convview.js";
import { editLast } from "./msgactions.js";
import { first } from "./hooks.js";
import { convPath, go } from "./router.js";
import { conv, on, state, upsertConv } from "./store.js";
import { toastError } from "./toast.js";

var form = document.getElementById("composer");
var banner = document.getElementById("composer-banner");
var composer = null;

function drawComposer() {
  var c = conv(state.route.convId);
  if (!c || state.route.view !== "conversation") return;
  var canPost = c.membership && !c.archived;
  form.hidden = !canPost;
  banner.hidden = canPost;
  if (!canPost) {
    banner.querySelector(".banner-text").textContent = c.archived
      ? "This channel is archived. You can read it, but nothing more can be posted."
      : "You're previewing #" + c.name + ".";
    banner.querySelector("[data-join]").hidden = !!c.archived;
    return;
  }
  if (composer.convId !== c.id || composer.threadId) composer.target(c.id, null, placeholderFor(c));
}

function join() {
  var id = state.route.convId;
  api("/api/v1/conversations/" + id + "/join").then(function (d) {
    upsertConv(d.conversation);
    drawComposer();
    composer.focus();
  }, toastError);
}

function onClick(e) {
  var who = e.target.closest("[data-user]");
  if (who) { first("profile:open", Number(who.getAttribute("data-user")), who); return; }
  var thread = e.target.closest("[data-open-thread]");
  if (thread) {
    var row = thread.closest("[data-conv-id]");
    var convId = row ? Number(row.getAttribute("data-conv-id")) : state.route.convId;
    go(convPath(convId, Number(thread.getAttribute("data-open-thread"))));
  }
}

if (form) {
  composer = new Composer(form, {
    onPending: showPending,
    onFailed: failPending,
    onEditLast: function () { editLast(state.route.convId, null); },
    onJoined: function (id) { go(convPath(id)); }
  });
  attach(composer);
  banner.querySelector("[data-join]").addEventListener("click", join);
  document.addEventListener("click", onClick);
  on("route", drawComposer);
  on("convs", function (c) { if (c && c.id === state.route.convId) drawComposer(); });
  document.addEventListener("keydown", function (e) {
    var typing = /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName);
    if (!typing && !e.ctrlKey && !e.metaKey && !e.altKey && e.key.length === 1 && !document.querySelector("dialog[open]")) {
      if (!form.hidden && state.route.view === "conversation") composer.focus();
    }
  });
}

export function mainComposer() { return composer; }
