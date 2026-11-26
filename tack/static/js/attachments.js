/* A message's files, drawn under its text ("message:attachments"): images
 * as previews (one at its own shape, several in a grid), video and audio
 * behind a play button (players.js), and anything else as a card to
 * download. Files are sealed (docs/ENCRYPTION.md#files): an image shows the
 * small preview its message carries at once, in a box sized from the
 * image's dimensions so the list doesn't move, and the full image is
 * fetched and opened only when the preview is too coarse for the box, or
 * to let a GIF play. A preview opens the lightbox. */
import { card } from "./filecard.js";
import { showsInline } from "./filekind.js";
import { opened, openedUrl } from "./fileopen.js";
import { provide } from "./hooks.js";
import { el } from "./names.js";
import { audio, video } from "./players.js";

var ONE_W = 360, ONE_H = 300;   // the largest a single image is drawn
var INLINE_MAX = 10 * 1024 * 1024, GIF_MAX = 20 * 1024 * 1024;

// The lightbox reads which file and message a preview shows from here.
export var shown = new WeakMap();

export function isPicture(f) {
  return f.kind === "image" && !!(f.thumb || showsInline(f));
}

// What to draw before the full image is open: it, if it already is.
export function previewSrc(f) { return openedUrl(f) || f.thumb || ""; }

// Whether the box needs the full image: no preview, a GIF (to play), or a
// preview coarser than the box on this screen.
function wantsFull(f, img) {
  if (!showsInline(f) || openedUrl(f)) return false;
  if (!f.thumb || f.mime === "image/gif") return f.size <= GIF_MAX;
  if (f.size > INLINE_MAX || !f.width || !f.height) return false;
  var box = img.getBoundingClientRect(), have = img.naturalWidth / f.width;
  var need = Math.max(box.width / f.width, box.height / f.height) * (window.devicePixelRatio || 1);
  return have < 1 && need > have * 1.25;
}

function sharpen(img) {
  var f = shown.get(img.parentNode).file;
  if (!wantsFull(f, img)) return;
  opened(f).then(function (got) { img.src = got.url; }, function () {});
}

var watcher = "IntersectionObserver" in window ? new IntersectionObserver(function (entries) {
  entries.forEach(function (e) {
    if (!e.target.isConnected) watcher.unobserve(e.target);   // redrawn: let it go
    if (!e.isIntersecting) return;
    watcher.unobserve(e.target);
    var img = e.target;
    (img.src ? img.decode() : Promise.resolve()).catch(function () {}).then(function () { sharpen(img); });
  });
}, { rootMargin: "300px" }) : null;

function picture(f, cls) {
  var img = el("img", cls);
  var src = previewSrc(f);
  if (src) img.src = src;
  img.alt = f.name;
  img.decoding = "async";
  img.draggable = false;
  if (watcher && !openedUrl(f)) watcher.observe(img);
  return img;
}

function tile(f, m, cls) {
  var btn = el("button", "att-img " + cls);
  btn.type = "button";
  btn.setAttribute("aria-label", "Open " + f.name);
  btn.setAttribute("data-file-id", f.id);
  shown.set(btn, { file: f, msg: m });
  btn.appendChild(picture(f));
  if (f.mime === "image/gif") btn.appendChild(el("span", "att-badge", "GIF"));
  return btn;
}

// One image at its own proportions, scaled down to fit ONE_W x ONE_H.
function single(f, m) {
  var btn = tile(f, m, "att-img--one");
  var w = f.width || 4, h = f.height || 3;
  var scale = f.width ? Math.min(1, ONE_W / w, ONE_H / h) : ONE_W / w;
  btn.style.aspectRatio = w + " / " + h;
  btn.style.width = Math.max(Math.round(w * scale), 48) + "px";
  return btn;
}

function gallery(images, m) {
  if (images.length === 1) return single(images[0], m);
  var cols = images.length === 2 || images.length === 4 ? 2 : 3;
  var grid = el("div", "att-grid");
  grid.style.setProperty("--cols", cols);
  grid.style.setProperty("--cell", cols === 2 ? "190px" : "150px");
  images.forEach(function (f) { grid.appendChild(tile(f, m, "att-img--cell")); });
  return grid;
}

function other(f) {
  if (f.kind === "video") return video(f);
  if (f.kind === "audio") return audio(f);
  return card(f);
}

export function attachments(m) {
  if (m.locked || m.broken || !m.files || !m.files.length) return null;
  var box = el("div", "att");
  var images = m.files.filter(isPicture);
  if (images.length) box.appendChild(gallery(images, m));
  m.files.filter(function (f) { return !isPicture(f); }).forEach(function (f) { box.appendChild(other(f)); });
  return box;
}

provide("message:attachments", attachments);
