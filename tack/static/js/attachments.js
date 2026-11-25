/* A message's files, drawn under its text ("message:attachments"): images
 * as previews (one at its own shape, several in a grid), video and audio
 * with the browser's player, and anything else as a card to download. Each
 * preview reserves its box from the image's size before it loads, so the
 * list doesn't move as they arrive. A preview opens the lightbox. */
import { describe, downloadButton, downloadUrl, showsInline, swatch } from "./filekind.js";
import { provide } from "./hooks.js";
import { el } from "./names.js";

var ONE_W = 360, ONE_H = 300;   // the largest a single image is drawn

// The lightbox reads which file and message a preview shows from here.
export var shown = new WeakMap();

export function isPicture(f) {
  return f.kind === "image" && !!(f.thumb_url || showsInline(f));
}

export function previewSrc(f) { return f.thumb_url || f.url; }

function picture(f, cls) {
  var img = el("img", cls);
  img.src = previewSrc(f);
  img.alt = f.name;
  img.loading = "lazy";
  img.decoding = "async";
  img.draggable = false;
  return img;
}

function tile(f, m, cls) {
  var btn = el("button", "att-img " + cls);
  btn.type = "button";
  btn.setAttribute("aria-label", "Open " + f.name);
  btn.setAttribute("data-file-id", f.id);
  btn.appendChild(picture(f));
  shown.set(btn, { file: f, msg: m });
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

function nameLink(f, cls) {
  var a = el("a", cls, f.name);
  var opens = /^(application\/pdf|text\/plain)$/.test(f.mime);
  a.href = opens ? f.url : downloadUrl(f);
  if (opens) { a.target = "_blank"; a.rel = "noopener"; } else a.setAttribute("download", f.name);
  return a;
}

function card(f, cls) {
  var box = el("div", "att-file " + (cls || ""));
  box.appendChild(swatch(f));
  var text = el("div", "att-file-text");
  text.append(nameLink(f, "att-file-name"), el("span", "att-file-meta", describe(f)));
  box.append(text, downloadButton(f, "att-file-dl"));
  return box;
}

function video(f) {
  var box = el("figure", "att-video");
  var player = el("video");
  player.controls = true;
  player.preload = "metadata";
  player.playsInline = true;
  player.src = f.url;
  player.setAttribute("aria-label", f.name);
  var cap = el("figcaption", "att-cap");
  cap.append(nameLink(f, "att-cap-name"), el("span", "att-cap-meta", describe(f)), downloadButton(f));
  box.append(player, cap);
  return box;
}

function audio(f) {
  var box = card(f, "att-audio");
  var player = el("audio");
  player.controls = true;
  player.preload = "metadata";
  player.src = f.url;
  player.setAttribute("aria-label", f.name);
  box.appendChild(player);
  return box;
}

function other(f) {
  if (f.kind === "video") return video(f);
  if (f.kind === "audio") return audio(f);
  return card(f);
}

export function attachments(m) {
  if (!m.files || !m.files.length) return null;
  var box = el("div", "att");
  var images = m.files.filter(isPicture);
  if (images.length) box.appendChild(gallery(images, m));
  m.files.filter(function (f) { return !isPicture(f); }).forEach(function (f) { box.appendChild(other(f)); });
  return box;
}

provide("message:attachments", attachments);
