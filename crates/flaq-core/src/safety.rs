//! The security code two people compare (docs/ENCRYPTION.md#trusting-keys).

use sha2::{Digest, Sha256};

use crate::Result;
use crate::codec::b64d;

/// One person: their account id (docs/IDENTITY.md), ECDH SPKI and signing
/// SPKI. On a server too old to send account ids, both apps use the user id
/// in decimal, which makes the code that server's apps always made.
pub struct Person<'a> {
    pub id: &'a str,
    pub public_key: &'a str,
    pub signing_key: &'a str,
}

fn half(p: &Person) -> Result<Vec<String>> {
    let mut hash = Sha256::new();
    hash.update(format!("flaq/safety|{}|", p.id).as_bytes());
    hash.update(b64d(p.public_key)?);
    hash.update(b64d(p.signing_key)?);
    let digest = hash.finalize();
    Ok((0..6)
        .map(|i| {
            let n = digest[5 * i..5 * i + 5].iter().fold(0u64, |acc, b| (acc << 8) | u64::from(*b));
            format!("{:05}", n % 100_000)
        })
        .collect())
}

/// Twelve groups of five digits, the lower account id's half first.
pub fn safety_code(a: &Person, b: &Person) -> Result<Vec<String>> {
    let (first, second) = if a.id <= b.id { (a, b) } else { (b, a) };
    Ok([half(first)?, half(second)?].concat())
}
