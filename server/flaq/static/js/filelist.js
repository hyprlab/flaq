/* A conversation's files as a list, for its details dialog
 * ("conversation:files"): newest first, each with who sent it, when, its
 * size and a download button, and a "Show more" at the end while there are
 * older ones. The server lists the messages that carry files, opened by
 * api.js like any others; the files' names and previews come from those
 * messages. An image's preview opens the lightbox. */
import { get } from "./api.js";
import { isPicture, previewSrc } from "./attachments.js";
import { nameButton } from "./filecard.js";
import { describe, swatch } from "./filekind.js";
import { downloadButton } from "./fileopen.js";
import { provide } from "./hooks.js";
import { openLightbox } from "./lightbox.js";
import { el } from "./names.js";
import { user } from "./store.js";
import { ago, full } from "./timefmt.js";

function lead(f, open) {
  var src = previewSrc(f);
  if (!isPicture(f) || !src) return swatch(f, "flist-lead");
  var btn = el("button", "flist-lead flist-thumb");
  btn.type = "button";
  btn.setAttribute("aria-label", "Open " + f.name);
  var img = el("img");
  img.src = src;
  img.alt = "";
  btn.appendChild(img);
  btn.addEventListener("click", open);
  return btn;
}

function row(r, open) {
  var f = r.file, li = el("li", "flist-row");
  var text = el("div", "flist-text");
  var when = el("time", null, ago(r.msg.created_at));
  when.dateTime = r.msg.created_at;
  when.title = full(r.msg.created_at);
  var meta = el("span", "flist-meta");
  meta.append(user(r.msg.user_id).display_name + " · ", when, " · " + describe(f));
  text.append(nameButton(f, "flist-name"), meta);
  li.append(lead(f, open), text, downloadButton(f, "flist-dl"));
  return li;
}

// One record a file, newest message first: {file, msg}.
function records(messages) {
  return [].concat.apply([], messages.map(function (m) {
    return (m.files || []).map(function (f) { return { file: f, msg: m }; });
  }));
}

function draw(root, convId) {
  var list = el("ul", "flist"), shown = [], last = null, locked = 0;
  var more = el("button", "btn btn--ghost btn--xs flist-more", "Show more");
  more.type = "button";
  more.hidden = true;
  var status = el("p", "flist-status", "Loading files…");
  root.replaceChildren(list, status, more);

  function opener(r) {
    return function () {
      var pictures = shown.filter(function (x) { return isPicture(x.file); });
      openLightbox(pictures, pictures.indexOf(r));
    };
  }

  function page(before) {
    more.disabled = true;
    var url = "/api/v1/conversations/" + convId + "/files?limit=50" + (before ? "&before=" + before : "");
    get(url).then(function (d) {
      if (d.messages.length) last = d.messages[d.messages.length - 1].id;
      locked += d.messages.filter(function (m) { return m.locked; }).length;
      var found = records(d.messages);
      shown = shown.concat(found);
      found.forEach(function (r) { list.appendChild(row(r, opener(r))); });
      status.hidden = shown.length > 0 && !locked;
      status.classList.remove("form-error");
      status.textContent = locked ? "Some files will appear when another member's app is online." : "No files have been shared here yet.";
      more.hidden = !d.more;
    }, function (err) {
      status.hidden = false;
      status.classList.add("form-error");
      status.textContent = err.message;
    }).finally(function () { more.disabled = false; });
  }

  more.addEventListener("click", function () { page(last); });
  page(null);
}

provide("conversation:files", function (convId, root) { draw(root, convId); });
