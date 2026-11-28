//! The gate's settings, from the environment, with what the Docker image
//! needs as defaults.

use std::path::PathBuf;

use anyhow::Context;
use rustls::pki_types::CertificateDer;

pub struct Config {
    /// The server's data directory: its key and the gate token are here.
    pub data_dir: PathBuf,
    /// Where the server listens, on loopback.
    pub upstream: String,
    /// The UDP port the apps and the Connects reach the gate on.
    pub port: u16,
    /// Roots to trust besides the web's, for a development Connect.
    pub extra_roots: Vec<CertificateDer<'static>>,
    /// Off for tests and for networks where they only cause noise.
    pub upnp: bool,
    pub mdns: bool,
}

fn flag(name: &str) -> bool {
    !matches!(std::env::var(name).as_deref(), Ok("0" | "false" | "no" | "off"))
}

fn roots(path: Option<String>) -> anyhow::Result<Vec<CertificateDer<'static>>> {
    let Some(path) = path.filter(|p| !p.is_empty()) else { return Ok(Vec::new()) };
    let pem = std::fs::read(&path).with_context(|| format!("reading {path}"))?;
    use rustls::pki_types::pem::PemObject;
    Ok(CertificateDer::pem_slice_iter(&pem).filter_map(Result::ok).collect())
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let var = |name: &str| std::env::var(name).ok();
        Ok(Self {
            data_dir: PathBuf::from(var("DATA_DIR").unwrap_or_else(|| "/data".into())),
            upstream: var("FLAQ_UPSTREAM").unwrap_or_else(|| "127.0.0.1:8000".into()),
            port: var("FLAQ_GATE_PORT").map(|p| p.parse()).transpose().context("FLAQ_GATE_PORT")?.unwrap_or(4433),
            extra_roots: roots(var("FLAQ_CONNECT_ROOTS"))?,
            upnp: flag("FLAQ_GATE_UPNP"),
            mdns: flag("FLAQ_GATE_MDNS"),
        })
    }
}
