//! The building blocks every format shares, end-to-end encryption
//! (docs/ENCRYPTION.md) and Connect (docs/CONNECT.md) alike: unpadded
//! base64url, HKDF with an empty salt, AES-256-GCM with random nonces, P-256
//! keys as SPKI and PKCS #8 DER, and ECDSA signatures as `r ‖ s`.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hkdf::Hkdf;
use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use p256::pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePrivateKey, EncodePublicKey};
use p256::{PublicKey, SecretKey};
use rand_core::{OsRng, RngCore};
use sha2::Sha256;

use crate::{Refused, Result};

pub fn b64e(data: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(data)
}

/// Accepts padded input too, as Python's decoder does.
pub fn b64d(text: &str) -> Result<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text.trim_end_matches('=')).map_err(|_| Refused::Malformed("base64"))
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    OsRng.fill_bytes(&mut out);
    out
}

pub fn hkdf(ikm: &[u8], info: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    Hkdf::<Sha256>::new(None, ikm).expand(info.as_bytes(), &mut out).expect("32 bytes fit HKDF");
    out
}

/// (nonce, ciphertext ‖ tag) under a fresh random nonce.
pub fn gcm_seal(key: &[u8; 32], plain: &[u8], aad: &[u8]) -> ([u8; 12], Vec<u8>) {
    let nonce = random::<12>();
    (nonce, gcm_seal_with(key, &nonce, plain, aad))
}

pub fn gcm_seal_with(key: &[u8; 32], nonce: &[u8; 12], plain: &[u8], aad: &[u8]) -> Vec<u8> {
    Aes256Gcm::new(key.into())
        .encrypt(Nonce::from_slice(nonce), Payload { msg: plain, aad })
        .expect("AES-GCM seals any length the formats use")
}

pub fn gcm_open(key: &[u8; 32], nonce: &[u8], ct: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    if nonce.len() != 12 {
        return Err(Refused::Malformed("nonce"));
    }
    Aes256Gcm::new(key.into())
        .decrypt(Nonce::from_slice(nonce), Payload { msg: ct, aad })
        .map_err(|_| Refused::Ciphertext)
}

pub fn key32(bytes: &[u8]) -> Result<[u8; 32]> {
    bytes.try_into().map_err(|_| Refused::Malformed("key"))
}

/// A public key as base64url SPKI DER.
pub fn spki(public: &PublicKey) -> String {
    b64e(public.to_public_key_der().expect("P-256 keys encode").as_bytes())
}

pub fn load_public(text: &str) -> Result<PublicKey> {
    PublicKey::from_public_key_der(&b64d(text)?).map_err(|_| Refused::Malformed("public key"))
}

pub fn pkcs8(secret: &SecretKey) -> String {
    b64e(secret.to_pkcs8_der().expect("P-256 keys encode").as_bytes())
}

pub fn load_private(text: &str) -> Result<SecretKey> {
    SecretKey::from_pkcs8_der(&b64d(text)?).map_err(|_| Refused::Malformed("private key"))
}

/// ECDSA P-256 with SHA-256 over `data`, as base64url `r ‖ s`.
pub fn sign(secret: &SecretKey, data: &[u8]) -> String {
    let sig: Signature = SigningKey::from(secret).sign(data);
    b64e(&sig.to_bytes())
}

pub fn verify(public_text: &str, data: &[u8], sig: &str) -> Result<()> {
    let raw = b64d(sig)?;
    let sig = Signature::from_slice(&raw).map_err(|_| Refused::Signature)?;
    let key = VerifyingKey::from(load_public(public_text)?);
    key.verify(data, &sig).map_err(|_| Refused::Signature)
}

/// The ECDH shared secret: the x coordinate, as WebCrypto's deriveBits gives it.
pub fn ecdh(secret: &SecretKey, public: &PublicKey) -> [u8; 32] {
    let shared = p256::ecdh::diffie_hellman(secret.to_nonzero_scalar(), public.as_affine());
    key32(shared.raw_secret_bytes().as_slice()).expect("P-256 secrets are 32 bytes")
}

pub fn new_key() -> SecretKey {
    SecretKey::random(&mut OsRng)
}
