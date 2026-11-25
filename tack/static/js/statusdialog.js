/* Set a status (partials/status.html): an emoji from the picker, a few
 * words, a suggestion to start from, and when it clears. Opened from the
 * me menu (memenu.js). The suggestions stay in view, so the dialog doesn't
 * change size under the pointer. */
import { put, setBusy } from "./api.js";
import { closeDialog, onOpen, openDialog } from "./dialogs.js";
import { formError } from "./dom.js";
import { first, has } from "./hooks.js";
import { el } from "./names.js";
import { closePopover, openPopover } from "./popover.js";
import { remember } from "./restore.js";
import { state, upsertUser } from "./store.js";
import { clock } from "./timefmt.js";

var dialog = document.getElementById("status-modal");
var FALLBACK = ["💬", "🗓️", "🚌", "🤒", "🌴", "🏡", "🍔", "☕", "🎧", "📚", "✈️", "🎉", "🤔", "👀", "🔕", "🚀"];
var emoji = "", keepMinutes = null;

function $(id) { return document.getElementById(id); }

function draw() {
  var text = $("status-text").value;
  $("status-emoji").classList.toggle("has-emoji", !!emoji);
  $("status-emoji").querySelector(".status-emoji-char").textContent = emoji;
  $("status-reset").hidden = !(text || emoji);
}

function setEmoji(value) {
  emoji = typeof value === "string" ? value : (value && (value.char || value.emoji)) || "";
  draw();
}

// When the status set now should clear, as minutes from now; null never.
export function minutesFor(choice) {
  if (choice === "never") return null;
  if (choice === "keep") return keepMinutes;
  if (/^\d+$/.test(choice)) return Number(choice);
  var end = new Date();
  if (choice === "week") end.setDate(end.getDate() + (7 - end.getDay()) % 7);
  end.setHours(23, 59, 0, 0);
  return Math.max(1, Math.ceil((end - Date.now()) / 60000));
}

// An expiring status keeps its time unless another is chosen.
function keepOption(status) {
  var select = $("status-clear"), old = select.querySelector('option[value="keep"]');
  if (old) old.remove();
  keepMinutes = null;
  if (!status.expires_at || !status.text) return "never";
  keepMinutes = Math.max(1, Math.ceil((new Date(status.expires_at) - Date.now()) / 60000));
  var opt = el("option", null, "Until " + clock(status.expires_at));
  opt.value = "keep";
  select.insertBefore(opt, select.firstChild);
  return "keep";
}

function fill(values) {
  emoji = values.emoji || "";
  $("status-text").value = values.text || "";
  $("status-clear").value = values.clear || "never";
  formError($("status-error"), "");
  draw();
}

function pickEmoji(anchor) {
  if (has("picker:open")) { first("picker:open", anchor, setEmoji); return; }
  var grid = el("div", "menupop status-emoji-grid");
  FALLBACK.forEach(function (ch) {
    var b = el("button", "status-emoji-opt", ch);
    b.type = "button";
    b.addEventListener("click", function () { closePopover(); setEmoji(ch); });
    grid.appendChild(b);
  });
  openPopover(grid, anchor);
}

function submit(e) {
  e.preventDefault();
  var text = $("status-text").value.trim(), btn = dialog.querySelector('[type="submit"]');
  var body = { emoji: text && !emoji ? "💬" : emoji, text: text, minutes: minutesFor($("status-clear").value) };
  setBusy(btn, true);
  put("/api/v1/me/status", body).then(function (d) {
    upsertUser(d.user);
    closeDialog(dialog);
  }, function (err) {
    formError($("status-error"), err.message);
  }).then(function () { setBusy(btn, false); });
}

if (dialog) {
  onOpen("status-modal", function () {
    var status = state.me.status || {};
    fill({ emoji: status.emoji, text: status.text, clear: keepOption(status) });
  });
  $("status-text").addEventListener("input", draw);
  $("status-emoji").addEventListener("click", function (e) { pickEmoji(e.currentTarget); });
  $("status-reset").addEventListener("click", function () {
    fill({});
    $("status-text").focus();
  });
  dialog.querySelectorAll(".status-preset").forEach(function (b) {
    b.addEventListener("click", function () {
      fill({ emoji: b.dataset.emoji, text: b.dataset.text, clear: b.dataset.clear });
      $("status-text").focus();
    });
  });
  $("status-form").addEventListener("submit", submit);
  remember("status-modal", {
    save: function () { return { emoji: emoji, text: $("status-text").value, clear: $("status-clear").value }; },
    restore: function (d, s) {
      openDialog("status-modal");
      if (s) fill(s);
    }
  });
}
