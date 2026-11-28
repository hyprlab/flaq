/* Deriving from a password, in the browser (docs/ENCRYPTION.md#passwords-and-the-identity):
 * the sign-in secret the console sends instead of the password, for signing
 * in, setting up the server and setting someone's password. The keys
 * themselves are the apps' business; the console never makes or opens them. */
import { get } from "./api.js";
import { b64d, b64e, hkdf, pbkdf2 } from "./e2e-codec.js";

// {auth}: what is sent instead of the password.
export async function derive(email, password) {
  var pre = await get("/api/v1/auth/prelogin?email=" + encodeURIComponent(email.trim()));
  var master = await pbkdf2(password, b64d(pre.salt), pre.iterations);
  return { auth: b64e(await hkdf(master, "flaq/auth")) };
}
