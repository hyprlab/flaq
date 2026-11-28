//! The relay's settings, from the environment.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::ops::RangeInclusive;
use std::path::PathBuf;

use anyhow::{Context, bail};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

pub struct Config {
    /// Where gates' tunnels arrive (UDP).
    pub bind: SocketAddr,
    /// The certificate-authority certificate for the relay's host, and its key.
    pub certs: Vec<CertificateDer<'static>>,
    pub key: PrivateKeyDer<'static>,
    /// The address apps reach gates at, and the ports handed out on it.
    pub public: IpAddr,
    pub ports: RangeInclusive<u16>,
    /// Access key -> bytes it may carry a month.
    pub keys: HashMap<String, u64>,
    pub usage_file: PathBuf,
}

/// "key bytes, key bytes": the operator's access keys and their monthly allowances.
pub fn parse_keys(text: &str) -> anyhow::Result<HashMap<String, u64>> {
    let mut keys = HashMap::new();
    for entry in text.split([',', '\n']).map(str::trim).filter(|e| !e.is_empty()) {
        let (key, bytes) = entry.split_once(char::is_whitespace).context("each key needs its allowance in bytes")?;
        keys.insert(key.to_owned(), bytes.trim().parse().with_context(|| format!("{bytes} isn't a number of bytes"))?);
    }
    Ok(keys)
}

fn range(text: &str) -> anyhow::Result<RangeInclusive<u16>> {
    let (low, high) = text.split_once('-').context("RELAY_PORTS is a range, such as 40000-40999")?;
    Ok(low.trim().parse()?..=high.trim().parse()?)
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        let bind: SocketAddr = var("RELAY_BIND").unwrap_or_else(|| "0.0.0.0:7443".into()).parse()?;
        let cert = var("RELAY_CERT").context("RELAY_CERT, a PEM certificate for the relay's host, is required")?;
        let key = var("RELAY_KEY").context("RELAY_KEY, the certificate's PEM key, is required")?;
        let keys = match (var("RELAY_KEYS"), var("RELAY_KEYS_FILE")) {
            (Some(text), _) => parse_keys(&text)?,
            (None, Some(path)) => {
                parse_keys(&std::fs::read_to_string(&path).with_context(|| format!("reading {path}"))?)?
            }
            _ => bail!("RELAY_KEYS or RELAY_KEYS_FILE: the access keys gates may use"),
        };
        let public = match var("RELAY_PUBLIC") {
            Some(ip) => ip.parse().context("RELAY_PUBLIC is an IP address")?,
            None if !bind.ip().is_unspecified() => bind.ip(),
            None => bail!("RELAY_PUBLIC, the relay's public IP address, is required when RELAY_BIND is 0.0.0.0"),
        };
        Ok(Self {
            bind,
            certs: CertificateDer::pem_file_iter(&cert)?.collect::<Result<_, _>>().context("reading RELAY_CERT")?,
            key: PrivateKeyDer::from_pem_file(&key).context("reading RELAY_KEY")?,
            public,
            ports: range(&var("RELAY_PORTS").unwrap_or_else(|| "40000-40999".into()))?,
            keys,
            usage_file: var("RELAY_USAGE").unwrap_or_else(|| "/data/relay-usage.json".into()).into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_come_with_their_allowances() {
        let keys = parse_keys("ana 1000, bob 2000\ncarol 5").unwrap();
        assert_eq!((keys["ana"], keys["bob"], keys["carol"]), (1000, 2000, 5));
        assert!(parse_keys("ana").is_err() && parse_keys("ana lots").is_err());
        assert_eq!(range("40000-40002").unwrap().count(), 3);
    }
}
