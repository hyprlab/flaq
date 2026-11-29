/* The page's translations, from the catalog the server put in it as JSON
 * (base.html, i18n.js_catalog in i18n.py); without one, English:
 *
 *   _("Saved")
 *   _("Signed in as %(name)s", { name: me.name })
 *   ngettext("%(n)s file", "%(n)s files", count)   // %(n)s is the count
 *
 * tools/i18n.py finds these calls and puts their text in locale/server.pot. */

var data = {};
try { data = JSON.parse((document.getElementById("i18n") || {}).textContent || "{}"); } catch (e) { data = {}; }
var messages = data.messages || {};

// A language's plural rule: the C expression from its catalog's Plural-Forms.
var OPS = [["||"], ["&&"], ["==", "!="], ["<=", ">=", "<", ">"], ["+", "-"], ["*", "/", "%"]];

function apply(op, a, b) {
  var r = { "||": a || b, "&&": a && b, "==": a === b, "!=": a !== b, "<=": a <= b, ">=": a >= b,
    "<": a < b, ">": a > b, "+": a + b, "-": a - b, "*": a * b, "/": Math.floor(a / b), "%": a % b }[op];
  return typeof r === "boolean" ? +r : r;
}

function parse(tokens) {
  var at = 0;
  function eat(t) { if (tokens[at] === t) { at++; return true; } return false; }
  function unary() {
    if (eat("!")) { var inner = unary(); return function (n) { return +!inner(n); }; }
    if (eat("(")) { var e = ternary(); eat(")"); return e; }
    var t = tokens[at++];
    return t === "n" ? function (n) { return n; } : function () { return Number(t); };
  }
  function binary(level) {
    if (level === OPS.length) return unary();
    var left = binary(level + 1);
    while (OPS[level].indexOf(tokens[at]) >= 0) {
      var op = tokens[at++], l = left, r = binary(level + 1);
      left = function (n) { return apply(op, l(n), r(n)); };
    }
    return left;
  }
  function ternary() {
    var cond = binary(0);
    if (!eat("?")) return cond;
    var yes = ternary(); eat(":"); var no = ternary();
    return function (n) { return cond(n) ? yes(n) : no(n); };
  }
  return ternary();
}

function rule(header) {
  var m = /plural\s*=\s*([^;]+)/.exec(header || "");
  var tokens = (m ? m[1] : "n != 1").match(/\|\||&&|[=!<>]=|\d+|[n?:<>+\-*\/%!()]/g) || ["0"];
  return parse(tokens);
}

var form = rule(data.plural);

function fill(text, values) {
  if (!values) return text;
  return text.replace(/%\((\w+)\)s/g, function (all, key) { return key in values ? String(values[key]) : all; });
}

// The page's language, for dates and numbers that follow its text.
export var lang = document.documentElement.lang || undefined;

// A count, grouped the page language's way: 1,234 or 1.234.
export function number(n) {
  return new Intl.NumberFormat(lang).format(n);
}

export function _(text, values) {
  var found = messages[text];
  return fill(typeof found === "string" ? found : text, values);
}

export function ngettext(one, other, n, values) {
  var forms = messages[one];
  var text = Array.isArray(forms) ? forms[Math.min(form(n), forms.length - 1)] : (n === 1 ? one : other);
  return fill(text, Object.assign({ n: n }, values));
}
