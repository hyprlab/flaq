/* The primitives end-to-end encryption is built from (docs/ENCRYPTION.md),
 * over WebCrypto: base64url, UTF-8, HKDF, AES-256-GCM, ECDSA in r‖s form,
 * and ECDH, all on P-256. Nothing here knows about Tack's formats. */
var subtle = crypto.subtle;
var EC = { name: "ECDH", namedCurve: "P-256" };
var SIGN = { name: "ECDSA", namedCurve: "P-256" };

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

export function utf8(text) { return new TextEncoder().encode(text); }
export function fromUtf8(bytes) { return new TextDecoder().decode(bytes); }

export function concat() {
  var parts = Array.prototype.map.call(arguments, function (p) { return new Uint8Array(p); });
  var out = new Uint8Array(parts.reduce(function (n, p) { return n + p.length; }, 0)), at = 0;
  parts.forEach(function (p) { out.set(p, at); at += p.length; });
  return out;
}

export function random(n) { return crypto.getRandomValues(new Uint8Array(n)); }

// HKDF-SHA256 with an empty salt: 32 bytes for info.
export async function hkdf(ikm, info) {
  var base = await subtle.importKey("raw", ikm, "HKDF", false, ["deriveBits"]);
  var bits = await subtle.deriveBits({ name: "HKDF", hash: "SHA-256", salt: new Uint8Array(0), info: utf8(info) }, base, 256);
  return new Uint8Array(bits);
}

export function aesKey(raw, extractable) {
  return subtle.importKey("raw", raw, "AES-GCM", !!extractable, ["encrypt", "decrypt"]);
}

export function hmacKey(raw) {
  return subtle.importKey("raw", raw, { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
}

export async function seal(key, plain, aad, iv) {
  iv = iv || random(12);
  var ct = await subtle.encrypt({ name: "AES-GCM", iv: iv, additionalData: aad }, key, plain);
  return { iv: iv, ct: new Uint8Array(ct) };
}

export async function open(key, iv, ct, aad) {
  return new Uint8Array(await subtle.decrypt({ name: "AES-GCM", iv: iv, additionalData: aad }, key, ct));
}

export async function hmacHex(key, text, bytes) {
  var mac = new Uint8Array(await subtle.sign("HMAC", key, utf8(text)));
  return Array.from(mac.subarray(0, bytes), function (b) { return b.toString(16).padStart(2, "0"); }).join("");
}

// ———— elliptic curves ————

export function newEcdh(extractable) { return subtle.generateKey(EC, extractable, ["deriveBits"]); }
export function newSigning(extractable) { return subtle.generateKey(SIGN, extractable, ["sign", "verify"]); }

export async function spki(publicKey) { return b64e(await subtle.exportKey("spki", publicKey)); }
export async function pkcs8(privateKey) { return b64e(await subtle.exportKey("pkcs8", privateKey)); }

export function ecdhPublic(text) { return subtle.importKey("spki", b64d(text), EC, false, []); }
export function signingPublic(text) { return subtle.importKey("spki", b64d(text), SIGN, false, ["verify"]); }
export function ecdhPrivate(text) { return subtle.importKey("pkcs8", b64d(text), EC, false, ["deriveBits"]); }
export function signingPrivate(text) { return subtle.importKey("pkcs8", b64d(text), SIGN, false, ["sign"]); }

export async function agree(privateKey, publicKey) {
  return new Uint8Array(await subtle.deriveBits({ name: "ECDH", public: publicKey }, privateKey, 256));
}

export async function sign(privateKey, data) {
  return b64e(await subtle.sign({ name: "ECDSA", hash: "SHA-256" }, privateKey, data));
}

export function verify(publicKey, data, sig) {
  return subtle.verify({ name: "ECDSA", hash: "SHA-256" }, publicKey, b64d(sig), data);
}

export async function pbkdf2(password, salt, iterations) {
  var base = await subtle.importKey("raw", utf8(password), "PBKDF2", false, ["deriveBits"]);
  return new Uint8Array(await subtle.deriveBits({ name: "PBKDF2", hash: "SHA-256", salt: salt, iterations: iterations }, base, 256));
}
