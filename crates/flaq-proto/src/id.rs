//! A server's id: `base32(SHA-256(SPKI)[0..16])`, lower case, RFC 4648
//! alphabet, unpadded, 26 characters (docs/CONNECT.md#identity).

use p256::PublicKey;
use p256::pkcs8::EncodePublicKey;
use sha2::{Digest, Sha256};

const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// The length every id has.
pub const LEN: usize = 26;

fn base32(data: &[u8]) -> String {
    let (mut out, mut buffer, mut bits) = (String::new(), 0u32, 0u32);
    for byte in data {
        buffer = (buffer << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buffer >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    out
}

/// The id of the server whose public key is `spki` (DER).
pub fn id_for(spki: &[u8]) -> String {
    base32(&Sha256::digest(spki)[..16])
}

pub fn id_of(public: &PublicKey) -> String {
    id_for(public.to_public_key_der().expect("P-256 keys encode").as_bytes())
}

/// Whether `text` has an id's shape, before anything is looked up by it.
pub fn looks_like_id(text: &str) -> bool {
    text.len() == LEN && text.bytes().all(|b| ALPHABET.contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base32_matches_rfc_4648() {
        assert_eq!(base32(b"foobar"), "mzxw6ytboi");
        assert_eq!(base32(b"f"), "my");
        assert_eq!(id_for(b"anything").len(), LEN);
        assert!(looks_like_id(&id_for(b"x")) && !looks_like_id("Q3K") && !looks_like_id(&"1".repeat(LEN)));
    }
}
