/* A conversation's files as a list, for its details dialog
 * ("conversation:files"): newest first, each with who sent it, when, its
 * size and a download button, and a "Show more" at the end while there are
 * older ones. An image's preview opens the lightbox. */
import { get } from "./api.js";
import { isPicture, previewSrc } from "./attachments.js";
import { describe, downloadButton, downloadUrl, swatch } from "./filekind.js";
import { provide } from "./hooks.js";
import { openLightbox } from "./lightbox.js";
import { el } from "./names.js";
import { user } from "./store.js";
import { ago, full } from "./timefmt.js";

function lead(f, open) {
  if (!isPicture(f)) return swatch(f, "flist-lead");
  var btn = el("button", "flist-lead flist-thumb");
  btn.type = "button";
  btn.setAttribute("aria-label", "Open " + f.name);
  var img = el("img");
  img.src = previewSrc(f);
  img.alt = "";
  img.loading = "lazy";
  btn.appendChild(img);
  btn.addEventListener("click", open);
  return btn;
}

function row(f, open) {
  var li = el("li", "flist-row");
  var text = el("div", "flist-text");
  var name = el("a", "flist-name", f.name);
  name.href = /^(image|video|audio)$/.test(f.kind) || f.mime === "application/pdf" ? f.url : downloadUrl(f);
  name.target = "_blank";
  name.rel = "noopener";
  var when = el("time", null, ago(f.created_at));
  when.dateTime = f.created_at;
  when.title = full(f.created_at);
  var meta = el("span", "flist-meta");
  meta.append(user(f.user_id).display_name + " · ", when, " · " + describe(f));
  text.append(name, meta);
  li.append(lead(f, open), text, downloadButton(f, "flist-dl"));
  return li;
}

function asRecord(f) { return { file: f, msg: { user_id: f.user_id, created_at: f.created_at } }; }

function draw(root, convId) {
  var list = el("ul", "flist"), files = [];
  var more = el("button", "btn btn--ghost btn--xs flist-more", "Show more");
  more.type = "button";
  more.hidden = true;
  var status = el("p", "flist-status", "Loading files…");
  root.replaceChildren(list, status, more);

  function opener(f) {
    return function () {
      var pictures = files.filter(isPicture);
      openLightbox(pictures.map(asRecord), pictures.indexOf(f));
    };
  }

  function page(before) {
    more.disabled = true;
    var url = "/api/v1/conversations/" + convId + "/files?limit=50" + (before ? "&before=" + before : "");
    get(url).then(function (d) {
      files = files.concat(d.files);
      d.files.forEach(function (f) { list.appendChild(row(f, opener(f))); });
      status.hidden = files.length > 0;
      status.classList.remove("form-error");
      status.textContent = "No files have been shared here yet.";
      more.hidden = !d.more;
    }, function (err) {
      status.hidden = false;
      status.classList.add("form-error");
      status.textContent = err.message;
    }).finally(function () { more.disabled = false; });
  }

  more.addEventListener("click", function () { page(files[files.length - 1].id); });
  page(null);
}

provide("conversation:files", function (convId, root) { draw(root, convId); });
