//! Files, sealed in 64 KiB chunks (docs/ENCRYPTION.md#files).

use crate::codec::{gcm_open, gcm_seal_with, random};
use crate::{Refused, Result};

const CHUNK: usize = 65536;
const MAGIC: &[u8] = b"FLAQE1";

fn nonce(prefix: &[u8], i: u32) -> [u8; 12] {
    let mut out = [0u8; 12];
    out[..8].copy_from_slice(prefix);
    out[8..].copy_from_slice(&i.to_be_bytes());
    out
}

fn aad(i: u32, last: bool) -> [u8; 5] {
    let b = i.to_be_bytes();
    [b[0], b[1], b[2], b[3], u8::from(last)]
}

pub fn seal_file(data: &[u8], file_key: &[u8; 32]) -> Vec<u8> {
    let prefix = random::<8>();
    let count = data.len().div_ceil(CHUNK).max(1);
    let mut out = Vec::with_capacity(14 + data.len() + count * 16);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&prefix);
    for i in 0..count {
        let chunk = &data[(i * CHUNK).min(data.len())..((i + 1) * CHUNK).min(data.len())];
        let i32 = i as u32;
        out.extend(gcm_seal_with(file_key, &nonce(&prefix, i32), chunk, &aad(i32, i == count - 1)));
    }
    out
}

pub fn open_file(blob: &[u8], file_key: &[u8; 32]) -> Result<Vec<u8>> {
    if blob.len() < 14 || &blob[..6] != MAGIC {
        return Err(Refused::Malformed("file"));
    }
    let (prefix, body) = (&blob[6..14], &blob[14..]);
    let sealed = CHUNK + 16;
    let count = body.len().div_ceil(sealed).max(1);
    let mut out = Vec::with_capacity(body.len());
    for i in 0..count {
        let part = &body[(i * sealed).min(body.len())..((i + 1) * sealed).min(body.len())];
        let i32 = i as u32;
        out.extend(gcm_open(file_key, &nonce(prefix, i32), part, &aad(i32, i == count - 1))?);
    }
    Ok(out)
}
