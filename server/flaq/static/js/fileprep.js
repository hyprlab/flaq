/* What a message says about a file besides its bytes, worked out in the
 * browser before it is sealed: its type, its kind, an image's or video's
 * size, and a small preview (docs/ENCRYPTION.md#files). The preview is a
 * WebP data URL, longest side about 400 pixels and under about 40 KB, so a
 * message can show the picture before anyone downloads the file. Anything
 * that can't be read just goes without a preview. */
import { kindOf } from "./filekind.js";

var SIDE = 400, BUDGET = 40 * 1024, POSTER_WAIT = 5000;

function canvasFor(source, w, h, side) {
  var scale = Math.min(1, side / Math.max(w, h));
  var canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(w * scale));
  canvas.height = Math.max(1, Math.round(h * scale));
  canvas.getContext("2d").drawImage(source, 0, 0, canvas.width, canvas.height);
  return canvas;
}

function encode(canvas, type, quality) {
  return new Promise(function (resolve) { canvas.toBlob(resolve, type, quality); });
}

function dataUrl(blob) {
  return new Promise(function (resolve, reject) {
    var reader = new FileReader();
    reader.onload = function () { resolve(reader.result); };
    reader.onerror = function () { reject(reader.error); };
    reader.readAsDataURL(blob);
  });
}

// WebP where the browser writes it (Safari doesn't: JPEG there), smaller
// and smaller until it fits the budget.
async function thumbOf(source, w, h) {
  for (var side of [SIDE, 300, 200]) {
    var canvas = canvasFor(source, w, h, side);
    for (var quality of [0.8, 0.6, 0.45]) {
      var blob = await encode(canvas, "image/webp", quality);
      if (blob && blob.type !== "image/webp") blob = await encode(canvas, "image/jpeg", quality);
      if (blob && blob.size <= BUDGET) return dataUrl(blob);
    }
  }
  return null;
}

async function imageFacts(file) {
  var bitmap = await createImageBitmap(file);
  try {
    return { width: bitmap.width, height: bitmap.height, thumb: await thumbOf(bitmap, bitmap.width, bitmap.height) };
  } finally {
    bitmap.close();
  }
}

// A frame a second in (or a tenth of the way, for a short clip).
function posterFrame(file) {
  return new Promise(function (resolve, reject) {
    var url = URL.createObjectURL(file), video = document.createElement("video");
    var timer = setTimeout(function () { finish(null, new Error("too slow")); }, POSTER_WAIT);
    function finish(value, err) {
      clearTimeout(timer);
      video.removeAttribute("src");
      video.load();
      URL.revokeObjectURL(url);
      if (err) reject(err); else resolve(value);
    }
    video.muted = true;
    video.preload = "auto";
    video.onloadedmetadata = function () { video.currentTime = Math.min(1, (video.duration || 0) / 10); };
    video.onseeked = function () {
      var w = video.videoWidth, h = video.videoHeight;
      if (!w || !h) { finish({}); return; }
      thumbOf(video, w, h).then(function (thumb) { finish({ width: w, height: h, thumb: thumb }); }, function (e) { finish(null, e); });
    };
    video.onerror = function () { finish(null, new Error("unreadable")); };
    video.src = url;
  });
}

// {mime, kind, width, height, thumb} for a file about to be sealed.
export async function describeFile(file) {
  var mime = file.type || "application/octet-stream", kind = kindOf(mime);
  var facts = {};
  try {
    if (kind === "image" && mime !== "image/svg+xml") facts = await imageFacts(file);
    else if (kind === "video") facts = await posterFrame(file);
  } catch (_) {
    facts = {};
  }
  return { mime: mime, kind: kind, width: facts.width || null, height: facts.height || null, thumb: facts.thumb || null };
}
