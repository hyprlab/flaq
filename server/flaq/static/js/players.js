/* Video and audio in a message. Both are sealed, so neither streams: each
 * waits behind a play button (a video over its poster frame, when its
 * message carries one), and the first press fetches and opens the file,
 * then plays it from memory with the browser's own controls. */
import { card, nameButton } from "./filecard.js";
import { describe, swatch } from "./filekind.js";
import { busyWhile, downloadButton, opened } from "./fileopen.js";
import { icon } from "./icons.js";
import { el } from "./names.js";

function player(tag, f, url) {
  var media = el(tag);
  media.controls = true;
  media.playsInline = true;
  media.src = url;
  media.setAttribute("aria-label", f.name);
  return media;
}

// Fetch and open on the button's press; then swap the player in.
function playOn(btn, f, put) {
  btn.addEventListener("click", function () {
    busyWhile(btn, "Loading", function (p) {
      return opened(f, p).then(function (got) {
        var media = put(got.url);
        media.play().catch(function () {});
      });
    });
  });
}

function playMark() {
  var mark = el("span", "att-play");
  mark.appendChild(icon("play"));
  return mark;
}

export function video(f) {
  var box = el("figure", "att-video");
  var stage = el("button", "att-stage");
  stage.type = "button";
  stage.setAttribute("aria-label", "Play " + f.name);
  stage.style.aspectRatio = f.width && f.height ? f.width + " / " + f.height : "16 / 9";
  if (f.thumb) {
    var poster = el("img", "att-poster");
    poster.src = f.thumb;
    poster.alt = "";
    stage.appendChild(poster);
  }
  stage.appendChild(playMark());
  playOn(stage, f, function (url) {
    var media = player("video", f, url);
    media.style.aspectRatio = stage.style.aspectRatio;
    if (f.thumb) media.poster = f.thumb;
    stage.replaceWith(media);
    return media;
  });
  var cap = el("figcaption", "att-cap");
  cap.append(nameButton(f, "att-cap-name"), el("span", "att-cap-meta", describe(f)), downloadButton(f));
  box.append(stage, cap);
  return box;
}

export function audio(f) {
  var btn = el("button", "att-listen");
  btn.type = "button";
  btn.setAttribute("aria-label", "Play " + f.name);
  btn.title = "Play";
  btn.appendChild(icon("play"));
  var box = card(f, "att-audio", btn);
  playOn(btn, f, function (url) {
    var media = player("audio", f, url);
    btn.replaceWith(swatch(f));
    box.appendChild(media);
    return media;
  });
  return box;
}
