/* A file as a card: its type swatch (or a lead of the caller's), its name,
 * what it is and how big, and a download button. The name opens a PDF or a
 * text file in a tab of its own and saves anything else, under its real
 * name, once the file is fetched and opened (fileopen.js). Messages and the
 * files list both draw files this way. */
import { describe, swatch } from "./filekind.js";
import { busyWhile, downloadButton, openInTab, save } from "./fileopen.js";
import { el } from "./names.js";

// The file's name as a button: a PDF or text file opens in a tab, the rest save.
export function nameButton(f, cls) {
  var btn = el("button", cls, f.name);
  btn.type = "button";
  var inTab = /^(application\/pdf|text\/plain)$/.test(f.mime);
  btn.title = inTab ? "Open " + f.name : "Download " + f.name;
  btn.addEventListener("click", function () {
    busyWhile(btn, inTab ? "Opening" : "Downloading", function (p) { return inTab ? openInTab(f, p) : save(f, p); });
  });
  return btn;
}

export function card(f, cls, lead) {
  var box = el("div", "att-file " + (cls || ""));
  box.appendChild(lead || swatch(f));
  var text = el("div", "att-file-text");
  text.append(nameButton(f, "att-file-name"), el("span", "att-file-meta", describe(f)));
  box.append(text, downloadButton(f, "att-file-dl"));
  return box;
}

