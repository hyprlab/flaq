/* Settings > Profile: the photo, full name, @username, title and time zone.
 * The form follows the signed-in person's record in the store, so a change
 * saved on another device shows here unless this form has unsaved edits. */
import { patch, del, setBusy, upload } from "./api.js";
import { formError } from "./dom.js";
import { avatar } from "./names.js";
import { on, state, upsertUser } from "./store.js";
import { toast, toastError } from "./toast.js";

var form = document.getElementById("profile-form");
var FIELDS = ["name", "handle", "title", "timezone"];
var zonesFilled = false;

function input(field) { return document.getElementById("profile-" + field); }

function detectedZone() {
  try { return Intl.DateTimeFormat().resolvedOptions().timeZone || ""; } catch (_) { return ""; }
}

// "Europe/Paris (GMT+1)"; the offset is left out where the browser can't say.
function zoneLabel(zone) {
  var label = zone.replace(/_/g, " ");
  try {
    var parts = new Intl.DateTimeFormat("en-US", { timeZone: zone, timeZoneName: "shortOffset" })
      .formatToParts(new Date());
    var offset = parts.find(function (p) { return p.type === "timeZoneName"; });
    if (offset) label += " (" + offset.value + ")";
  } catch (_) {}
  return label;
}

function addZone(select, zone) {
  var opt = document.createElement("option");
  opt.value = zone;
  opt.textContent = zone ? zoneLabel(zone) : "Not set";
  select.appendChild(opt);
}

// Built once, when the section is first shown: some 400 zones.
function fillZones() {
  if (zonesFilled) return;
  zonesFilled = true;
  var select = input("timezone");
  var zones = typeof Intl.supportedValuesOf === "function" ? Intl.supportedValuesOf("timeZone") : [];
  var wanted = [state.me.timezone, detectedZone()].filter(Boolean);
  wanted.forEach(function (z) { if (zones.indexOf(z) === -1) zones = zones.concat([z]); });
  select.replaceChildren();
  zones.sort().forEach(function (z) { addZone(select, z); });
  fill();
}

function saved() {
  var me = state.me;
  return { name: me.name || "", handle: me.handle, title: me.title || "", timezone: me.timezone || "" };
}

function current() {
  var values = {};
  FIELDS.forEach(function (f) { values[f] = input(f).value.trim(); });
  values.handle = values.handle.replace(/^@/, "");
  return values;
}

function changes() {
  var now = current(), was = saved(), diff = {};
  FIELDS.forEach(function (f) { if (now[f] !== was[f]) diff[f] = now[f]; });
  return diff;
}

function refresh() {
  document.getElementById("profile-save").disabled = !Object.keys(changes()).length;
}

// The form from the record; an empty time zone starts at this browser's.
function fill() {
  var was = saved();
  FIELDS.forEach(function (f) { input(f).value = was[f]; });
  var guess = !was.timezone && zonesFilled ? detectedZone() : "";
  if (guess) input("timezone").value = guess;
  document.getElementById("profile-tz-hint").hidden = !guess || input("timezone").value !== guess;
  drawPhoto();
  refresh();
}

function drawPhoto(previewUrl) {
  var box = document.getElementById("profile-av");
  var face = avatar(state.me.id, 84);
  if (previewUrl) {
    var img = document.createElement("img");
    img.src = previewUrl;
    img.alt = "";
    face.replaceChildren(img);
    face.classList.add("is-uploading");
  }
  box.replaceChildren(face);
  document.getElementById("profile-photo-remove").hidden = !state.me.avatar_url || !!previewUrl;
}

function applied(data) {
  upsertUser(data.user);
  return data.user;
}

function onSubmit(e) {
  e.preventDefault();
  var diff = changes(), err = document.getElementById("profile-error");
  var btn = document.getElementById("profile-save");
  if (!Object.keys(diff).length) return;
  formError(err, null);
  setBusy(btn, true);
  patch("/api/v1/me", diff).then(function (data) {
    applied(data);
    fill();
    toast("Profile saved");
  }).catch(function (x) {
    formError(err, x.message);
  }).finally(function () { setBusy(btn, false); refresh(); });
}

function onPhoto() {
  var picker = input("photo"), file = picker.files[0];
  if (!file) return;
  var preview = URL.createObjectURL(file), data = new FormData();
  data.append("file", file);
  drawPhoto(preview);
  document.getElementById("profile-upload-label").textContent = "Uploading…";
  upload("/api/v1/me/avatar", data).then(applied).catch(toastError).finally(function () {
    URL.revokeObjectURL(preview);
    picker.value = "";
    document.getElementById("profile-upload-label").textContent = "Upload a photo";
    drawPhoto();
  });
}

function removePhoto() {
  del("/api/v1/me/avatar").then(applied).then(function () {
    drawPhoto();
    toast("Photo removed");
  }).catch(toastError);
}

if (form) {
  form.addEventListener("submit", onSubmit);
  form.addEventListener("input", refresh);
  form.addEventListener("change", refresh);
  input("photo").addEventListener("change", onPhoto);
  document.getElementById("profile-photo-remove").addEventListener("click", removePhoto);
  document.getElementById("settings-modal").addEventListener("settings:section", function (e) {
    if (e.detail === "profile") fillZones();
  });
  // Someone else's edit of this record (another tab, the phone) shows here,
  // unless this form holds edits of its own.
  on("users", function (u) {
    if (u.id !== state.me.id) return;
    if (Object.keys(changes()).length) drawPhoto();
    else fill();
  });
  fill();
}
