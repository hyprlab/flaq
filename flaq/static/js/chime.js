/* The notification sound: two soft sine notes made with WebAudio, so there is
 * no audio file to load. Browsers start audio only after a gesture, so the
 * context wakes on the first click or key. */
var ctx = null;

function context() {
  var AC = window.AudioContext || window.webkitAudioContext;
  if (!AC) return null;
  if (!ctx) ctx = new AC();
  return ctx;
}

function note(ac, freq, at, length) {
  var osc = ac.createOscillator(), gain = ac.createGain();
  osc.type = "sine";
  osc.frequency.value = freq;
  gain.gain.setValueAtTime(0.0001, at);
  gain.gain.exponentialRampToValueAtTime(0.12, at + 0.015);
  gain.gain.exponentialRampToValueAtTime(0.0001, at + length);
  osc.connect(gain);
  gain.connect(ac.destination);
  osc.start(at);
  osc.stop(at + length + 0.05);
}

export function chime() {
  var ac = context();
  if (!ac) return;
  if (ac.state === "suspended") ac.resume().catch(function () {});
  var t = ac.currentTime + 0.02;
  note(ac, 987.77, t, 0.3);          // B5
  note(ac, 1318.51, t + 0.1, 0.45);  // E6
}

function wake() {
  var ac = context();
  if (ac && ac.state === "suspended") ac.resume().catch(function () {});
}

["pointerdown", "keydown"].forEach(function (type) {
  document.addEventListener(type, wake, { once: true, capture: true });
});
