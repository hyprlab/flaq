/* Times as people read them, in their own time zone and locale. */
var timeFmt = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
var fullFmt = new Intl.DateTimeFormat(undefined, { dateStyle: "full", timeStyle: "short" });
var dayFmt = new Intl.DateTimeFormat(undefined, { weekday: "long", month: "long", day: "numeric" });
var yearFmt = new Intl.DateTimeFormat(undefined, { year: "numeric", month: "long", day: "numeric" });
var shortFmt = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });

export function parse(iso) { return iso ? new Date(iso) : null; }

export function clock(iso) { return timeFmt.format(parse(iso)); }

export function full(iso) { return fullFmt.format(parse(iso)); }

export function dayKey(iso) {
  var d = parse(iso);
  return d.getFullYear() + "-" + d.getMonth() + "-" + d.getDate();
}

function startOfDay(d) { return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime(); }

export function dayLabel(iso) {
  var d = parse(iso), today = startOfDay(new Date());
  var diff = Math.round((today - startOfDay(d)) / 86400000);
  if (diff === 0) return "Today";
  if (diff === 1) return "Yesterday";
  if (d.getFullYear() !== new Date().getFullYear()) return yearFmt.format(d);
  return dayFmt.format(d);
}

// "now", "5m", "3h", "Mon", "Nov 3": for lists where space is short.
export function ago(iso) {
  var d = parse(iso), seconds = (Date.now() - d.getTime()) / 1000;
  if (seconds < 60) return "now";
  if (seconds < 3600) return Math.floor(seconds / 60) + "m";
  if (seconds < 86400) return Math.floor(seconds / 3600) + "h";
  if (seconds < 6 * 86400) return dayLabel(iso).slice(0, 3);
  return shortFmt.format(d);
}

export function minutesBetween(a, b) {
  return Math.abs(parse(b).getTime() - parse(a).getTime()) / 60000;
}
