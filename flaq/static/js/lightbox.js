/* The image viewer. A click on a message's image opens it at full size;
 * the arrow keys, the side buttons or a swipe step through the other
 * images loaded in the same list, and a swipe down closes it on a phone.
 * The preview the message carries shows at once; the full image is fetched
 * and opened (fileopen.js) and replaces it, and its neighbors are opened
 * ahead so stepping is quick. */
import { isPicture, previewSrc, shown } from "./attachments.js";
import { closeDialog } from "./dialogs.js";
import { formatSize, showsInline } from "./filekind.js";
import { busyWhile, opened, openedUrl, openInTab, save } from "./fileopen.js";
import { avatar } from "./names.js";
import { user } from "./store.js";
import { full } from "./timefmt.js";

var AHEAD_MAX = 10 * 1024 * 1024;   // neighbors opened ahead only up to this size
var box = document.getElementById("lightbox");
var img = box && box.querySelector(".lb-img");
var items = [], index = 0;

function ahead(i) {
  var it = items[(i + items.length) % items.length];
  if (it && showsInline(it.file) && it.file.size <= AHEAD_MAX) opened(it.file).catch(function () {});
}

function waiting(on, error) {
  box.querySelector(".lb-spin").hidden = !on;
  var note = box.querySelector(".lb-error");
  note.hidden = !error;
  note.textContent = error || "";
}

function load(it) {
  var f = it.file;
  var src = previewSrc(f);
  if (src) img.src = src; else img.removeAttribute("src");
  waiting(false, null);
  if (!showsInline(f) || openedUrl(f)) return;
  waiting(true, null);
  opened(f).then(function (got) {
    if (items[index] !== it) return;
    img.src = got.url;
    waiting(false, null);
  }, function (err) {
    if (items[index] === it) waiting(false, err.message);
  });
}

function header(it) {
  var f = it.file, who = user(it.msg.user_id);
  box.querySelector(".lb-face").replaceChildren(avatar(it.msg.user_id, 32));
  box.querySelector(".lb-name").textContent = f.name;
  box.querySelector(".lb-meta").textContent = who.display_name + " · " + full(it.msg.created_at) + " · " + formatSize(f.size);
  box.querySelector(".lb-count").textContent = items.length > 1 ? (index + 1) + " of " + items.length : "";
  box.querySelector(".lb-open").hidden = !showsInline(f);
}

function show(i) {
  index = (i + items.length) % items.length;
  var it = items[index];
  header(it);
  box.classList.toggle("is-single", items.length < 2);
  img.alt = it.file.name;
  load(it);
  ahead(index + 1);
  ahead(index - 1);
}

// records: [{file, msg}], in the order to step through.
export function openLightbox(records, start) {
  if (!box || !records.length) return;
  items = records;
  show(start || 0);
  if (!box.open) box.showModal();
  box.focus();   // not the first button: keys still work, and no ring shows
}

function step(by) { if (items.length > 1) show(index + by); }

// The images of the list (conversation, thread) the clicked one is in.
function openFrom(tile) {
  var scope = tile.closest(".msglist") || tile.closest(".att");
  var tiles = Array.prototype.slice.call(scope.querySelectorAll(".att-img")).filter(function (t) { return shown.has(t); });
  var records = tiles.map(function (t) { return shown.get(t); }).filter(function (r) { return isPicture(r.file); });
  openLightbox(records, Math.max(tiles.indexOf(tile), 0));
}

// A horizontal swipe steps; a swipe down closes.
function watchSwipe(stage) {
  var x0 = null, y0 = null;
  stage.addEventListener("pointerdown", function (e) {
    if (e.pointerType === "mouse") return;
    x0 = e.clientX;
    y0 = e.clientY;
  });
  stage.addEventListener("pointerup", function (e) {
    if (x0 === null) return;
    var dx = e.clientX - x0, dy = e.clientY - y0;
    x0 = null;
    if (Math.abs(dx) > 50 && Math.abs(dx) > Math.abs(dy)) step(dx < 0 ? 1 : -1);
    else if (dy > 90) closeDialog(box);
  });
  stage.addEventListener("pointercancel", function () { x0 = null; });
}

function act(sel, label, fn) {
  var btn = box.querySelector(sel);
  btn.addEventListener("click", function () {
    var f = items[index] && items[index].file;
    if (f) busyWhile(btn, label, function (p) { return fn(f, p); });
  });
}

if (box) {
  var stage = box.querySelector(".lb-stage");
  box.querySelector(".lb-prev").addEventListener("click", function () { step(-1); });
  box.querySelector(".lb-next").addEventListener("click", function () { step(1); });
  act(".lb-download", "Downloading", save);
  act(".lb-open", "Opening", openInTab);
  stage.addEventListener("click", function (e) { if (e.target === stage) closeDialog(box); });
  box.addEventListener("keydown", function (e) {
    if (e.key === "ArrowLeft") { e.preventDefault(); step(-1); }
    if (e.key === "ArrowRight") { e.preventDefault(); step(1); }
  });
  box.addEventListener("close", function () { img.removeAttribute("src"); items = []; waiting(false, null); });
  watchSwipe(stage);
  document.addEventListener("click", function (e) {
    var tile = e.target.closest(".att-img");
    if (tile && shown.has(tile)) openFrom(tile);
  });
}
