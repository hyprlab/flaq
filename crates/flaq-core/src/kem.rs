//! The quantum-safe half of a key exchange (docs/ENCRYPTION.md): ML-KEM-768
//! beside P-256's ECDH, never alone. Byte for byte as server/flaq/kem.py.
//!
//! An identity's ML-KEM key is a 64-byte seed; its public key travels raw,
//! in base64url, signed by the identity (`LABEL` ‖ the key) so a server
//! can't put another in its place.

use ml_kem::array::Array;
use ml_kem::ml_kem_768::{DecapsulationKey, EncapsulationKey};
use ml_kem::{Decapsulate, KeyExport};
use p256::SecretKey;

use crate::codec::{b64d, b64e, hkdf, random, sign, verify};
use crate::{Refused, Result};

pub const LABEL: &[u8] = b"flaq/kem|";

/// The private key: FIPS 203's (d, z).
pub type Seed = [u8; 64];

pub fn new_seed() -> Seed {
    random::<64>()
}

/// The public key, in base64url.
pub fn public_key(seed: &Seed) -> String {
    let dk = DecapsulationKey::from_seed(Array::from(*seed));
    b64e(dk.encapsulation_key().to_bytes().as_slice())
}

/// What the identity signs to vouch for its ML-KEM key.
pub fn signed(kem_public: &str) -> Result<Vec<u8>> {
    Ok([LABEL, &b64d(kem_public)?].concat())
}

/// The identity's signature over its ML-KEM key.
pub fn signature(signing: &SecretKey, kem_public: &str) -> Result<String> {
    Ok(sign(signing, &signed(kem_public)?))
}

/// Refused unless `kem_public` is an ML-KEM-768 key that the identity with
/// `signing_key` signed.
pub fn check(signing_key: &str, kem_public: &str, kem_sig: &str) -> Result<()> {
    load_public(kem_public)?;
    verify(signing_key, &signed(kem_public)?, kem_sig)
}

fn load_public(kem_public: &str) -> Result<EncapsulationKey> {
    let raw = b64d(kem_public)?;
    let key = Array::try_from(raw.as_slice()).map_err(|_| Refused::Malformed("ML-KEM key"))?;
    EncapsulationKey::new(&key).map_err(|_| Refused::Malformed("ML-KEM key"))
}

/// (ciphertext, shared secret) for the holder of `kem_public`.
pub fn encapsulate(kem_public: &str) -> Result<(Vec<u8>, [u8; 32])> {
    // The message FIPS 203 encapsulates: 32 bytes from the system's RNG,
    // as `encapsulate` would draw them, used once.
    let m = Array::from(random::<32>());
    let (ct, shared) = load_public(kem_public)?.encapsulate_deterministic(&m);
    Ok((ct.to_vec(), shared.into()))
}

pub fn decapsulate(seed: &Seed, ciphertext: &str) -> Result<[u8; 32]> {
    let dk = DecapsulationKey::from_seed(Array::from(*seed));
    let shared = dk.decapsulate_slice(&b64d(ciphertext)?).map_err(|_| Refused::Malformed("ML-KEM ciphertext"))?;
    Ok(shared.into())
}

/// A key-encryption key: from ECDH's shared secret alone, or from it
/// followed by ML-KEM's in a hybrid exchange.
pub fn kek(shared: [u8; 32], kss: Option<[u8; 32]>, info: &str) -> [u8; 32] {
    match kss {
        Some(kss) => hkdf(&[shared, kss].concat(), info),
        None => hkdf(&shared, info),
    }
}

/// ML-KEM's shared secret for a ciphertext received with an envelope, if
/// it came with one; refused when it did and `seed` is none to open it.
pub fn received(seed: Option<&Seed>, ciphertext: Option<&str>) -> Result<Option<[u8; 32]>> {
    match (ciphertext, seed) {
        (Some(ct), Some(seed)) => decapsulate(seed, ct).map(Some),
        (Some(_), None) => Err(Refused::Malformed("ML-KEM key")),
        (None, _) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::new_key;

    #[test]
    fn a_key_opens_what_was_sealed_for_it_and_only_its_identity_vouches_for_it() {
        let (seed, signing, other) = (new_seed(), new_key(), new_key());
        let public = public_key(&seed);
        let (ct, shared) = encapsulate(&public).unwrap();
        assert_eq!(decapsulate(&seed, &b64e(&ct)).unwrap(), shared);
        assert_ne!(decapsulate(&new_seed(), &b64e(&ct)).unwrap(), shared, "another key gets another secret");
        let sig = signature(&signing, &public).unwrap();
        let spki = |k: &SecretKey| crate::codec::spki(&k.public_key());
        assert!(check(&spki(&signing), &public, &sig).is_ok());
        assert!(check(&spki(&other), &public, &sig).is_err());
        assert!(check(&spki(&signing), &b64e(b"short"), &sig).is_err());
        assert!(decapsulate(&seed, &b64e(b"short")).is_err());
    }
}
