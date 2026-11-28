/* The primitives deriving from a password is built from (docs/ENCRYPTION.md),
 * over WebCrypto: base64url, UTF-8, PBKDF2 and HKDF. Nothing here knows
 * about Flaq's formats. */
var subtle = crypto.subtle;

export function b64e(bytes) {
  var u = new Uint8Array(bytes), s = "";
  for (var i = 0; i < u.length; i += 0x8000) s += String.fromCharCode.apply(null, u.subarray(i, i + 0x8000));
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function b64d(text) {
  var s = text.replace(/-/g, "+").replace(/_/g, "/");
  while (s.length % 4) s += "=";
  var bin = atob(s), out = new Uint8Array(bin.length);
  for (var i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

function utf8(text) { return new TextEncoder().encode(text); }

// HKDF-SHA256 with an empty salt: 32 bytes for info.
export async function hkdf(ikm, info) {
  var base = await subtle.importKey("raw", ikm, "HKDF", false, ["deriveBits"]);
  var bits = await subtle.deriveBits({ name: "HKDF", hash: "SHA-256", salt: new Uint8Array(0), info: utf8(info) }, base, 256);
  return new Uint8Array(bits);
}

export async function pbkdf2(password, salt, iterations) {
  var base = await subtle.importKey("raw", utf8(password), "PBKDF2", false, ["deriveBits"]);
  return new Uint8Array(await subtle.deriveBits({ name: "PBKDF2", hash: "SHA-256", salt: salt, iterations: iterations }, base, 256));
}
