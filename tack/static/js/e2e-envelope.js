/* Envelopes: an epoch's secret wrapped for one person's identity, signed by
 * whoever wrapped it (docs/ENCRYPTION.md#conversation-keys). */
import { aesKey, agree, b64d, b64e, concat, ecdhPublic, hkdf, newEcdh, open, seal, sign, spki, utf8, verify } from "./e2e-codec.js";

function label(convId, epoch, recipientId, version) {
  return "tack/wrap|" + convId + "|" + epoch + "|" + recipientId + "|" + version;
}

function signed(lab, by, kv, eph, iv, ct) {
  return concat(utf8(lab), utf8("|" + by + "|" + kv), eph, iv, ct);
}

// me: {id, version, sign}; recipient: {id, version, publicKey (SPKI text)}.
export async function wrap(secret, convId, epoch, recipient, me) {
  var eph = await newEcdh(true);
  var lab = label(convId, epoch, recipient.id, recipient.version);
  var kek = await aesKey(await hkdf(await agree(eph.privateKey, await ecdhPublic(recipient.publicKey)), lab));
  var sealed = await seal(kek, secret, utf8(lab));
  var ephText = await spki(eph.publicKey);
  var sig = await sign(me.sign, signed(lab, me.id, me.version, b64d(ephText), sealed.iv, sealed.ct));
  return { eph: ephText, iv: b64e(sealed.iv), ct: b64e(sealed.ct), by: me.id, kv: me.version, rv: recipient.version, sig: sig };
}

// me: {id, version, ecdh}; signer: the CryptoKey of env.by's identity env.kv.
export async function unwrap(env, convId, epoch, me, signer) {
  var lab = label(convId, epoch, me.id, me.version);
  var iv = b64d(env.iv), ct = b64d(env.ct), eph = b64d(env.eph);
  if (!(await verify(signer, signed(lab, env.by, env.kv, eph, iv, ct), env.sig))) throw new Error("bad envelope");
  var kek = await aesKey(await hkdf(await agree(me.ecdh, await ecdhPublic(env.eph)), lab));
  return open(kek, iv, ct, utf8(lab));
}
