/* What a file is, as the interface shows it: its size in words, a short
 * type label, the icon and swatch of its family, the kind the server is
 * told, and whether a browser can show it as an image. Shared by the
 * composer's tray, messages, the lightbox and the files list. */
import { icon } from "./icons.js";
import { el } from "./names.js";

var UNITS = ["KB", "MB", "GB"];

export function formatSize(bytes) {
  if (bytes < 1000) return bytes + (bytes === 1 ? " byte" : " bytes");
  var n = bytes / 1024, i = 0;
  while (n >= 1000 && i < UNITS.length - 1) { n /= 1024; i++; }
  return (n < 10 ? n.toFixed(1) : Math.round(n)) + " " + UNITS[i];
}

function extension(name) {
  var dot = (name || "").lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}

var FAMILIES = [
  ["pdf", /^pdf$/, "file"],
  ["archive", /^(zip|gz|tgz|tar|bz2|xz|7z|rar|zst)$/, "archive"],
  ["sheet", /^(xlsx?|ods|csv|tsv|numbers)$/, "file"],
  ["slides", /^(pptx?|odp|key)$/, "file"],
  ["doc", /^(docx?|odt|rtf|pages|txt|md)$/, "file"],
  ["code", /^(js|ts|py|rb|go|rs|java|c|h|cpp|cs|sh|json|ya?ml|toml|html|css|sql|xml)$/, "code"]
];

// The kind the server keeps for search filters: image, video, audio or file.
export function kindOf(mime) {
  var top = (mime || "").split("/")[0];
  return ["image", "video", "audio"].indexOf(top) !== -1 ? top : "file";
}

// {name, icon}: the family colors the swatch (media.css .ftype--<name>).
export function family(f) {
  if (f.kind === "image") return { name: "image", icon: "image" };
  if (f.kind === "video") return { name: "video", icon: "video" };
  if (f.kind === "audio") return { name: "audio", icon: "volume" };
  var ext = extension(f.name);
  var hit = FAMILIES.find(function (row) { return row[1].test(ext); });
  return hit ? { name: hit[0], icon: hit[2] } : { name: "file", icon: "file" };
}

// "PDF", "ZIP", "PNG"; "File" when the name has no extension.
export function typeLabel(f) {
  var ext = extension(f.name);
  return ext && ext.length <= 5 ? ext.toUpperCase() : "File";
}

export function describe(f) { return typeLabel(f) + " · " + formatSize(f.size); }

// The type swatch: an icon on a tinted square.
export function swatch(f, cls) {
  var fam = family(f), box = el("span", "ftype ftype--" + fam.name + (cls ? " " + cls : ""));
  box.appendChild(icon(fam.icon));
  return box;
}

// Formats every browser draws in an <img>; others (TIFF, HEIC) show their preview.
export function showsInline(f) {
  return /^image\/(png|jpeg|gif|webp|avif|bmp)$/.test(f.mime);
}

// Types a browser may show in a tab of its own: never HTML, SVG or XML,
// which would run as part of the app.
export function safeType(f) {
  var mime = (f.mime || "").toLowerCase();
  var plays = /^(video|audio)\/[\w.+-]+$/.test(mime) && !/xml/.test(mime);
  return showsInline({ mime: mime }) || plays || /^(application\/pdf|text\/plain)$/.test(mime) ? mime : "application/octet-stream";
}
