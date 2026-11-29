//! Connect's settings, from the environment.

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

pub struct Config {
    /// The host name apps and gates know this Connect by: what a gate's
    /// control proof names, and what invite links lead to.
    pub host: String,
    /// The domain in its accounts' handles, `@name@<handle_domain>`: the
    /// host, or a domain that serves this Connect's /.well-known/flaq
    /// (CONNECT_HANDLE_DOMAIN, docs/IDENTITY.md#handles).
    pub handle_domain: String,
    /// The certificate-authority certificate for `host`, and its key.
    pub certs: Vec<CertificateDer<'static>>,
    pub key: PrivateKeyDer<'static>,
    pub https_bind: SocketAddr,
    pub quic_bind: SocketAddr,
    /// The UDP port the world reaches `quic_bind` on.
    pub quic_port: u16,
    pub db: PathBuf,
    pub operator: String,
    pub policy_url: String,
    /// Where the invite page sends people without the app.
    pub download_url: String,
    /// Check addresses inside private networks too: for testing on one
    /// machine or in a lab, never for a Connect on the internet.
    pub probe_private: bool,
    /// Behind a reverse proxy: take who is asking from the X-Forwarded-For
    /// it adds, not from the connection, which is the proxy's.
    pub trust_proxy: bool,
}

fn addr(name: &str, fallback: &str) -> anyhow::Result<SocketAddr> {
    std::env::var(name).unwrap_or_else(|_| fallback.into()).parse().with_context(|| format!("{name} isn't an address"))
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        let host = var("CONNECT_HOST").context("CONNECT_HOST, this Connect's host name, is required")?;
        let cert_path = var("CONNECT_CERT").context("CONNECT_CERT, a PEM certificate for the host, is required")?;
        let key_path = var("CONNECT_KEY").context("CONNECT_KEY, the certificate's PEM key, is required")?;
        let certs = CertificateDer::pem_file_iter(&cert_path)
            .with_context(|| format!("reading {cert_path}"))?
            .collect::<Result<Vec<_>, _>>()
            .with_context(|| format!("reading {cert_path}"))?;
        let key = PrivateKeyDer::from_pem_file(&key_path).with_context(|| format!("reading {key_path}"))?;
        let handle_domain = var("CONNECT_HANDLE_DOMAIN").map(|d| d.to_lowercase()).unwrap_or_else(|| host.clone());
        let fits = handle_domain.chars().all(|ch| ch.is_ascii_alphanumeric() || "-.".contains(ch));
        if !fits || !handle_domain.contains('.') {
            anyhow::bail!("CONNECT_HANDLE_DOMAIN isn't a domain: {handle_domain}");
        }
        let quic_bind = addr("CONNECT_QUIC", "0.0.0.0:443")?;
        let quic_port = var("CONNECT_QUIC_PORT").map(|p| p.parse()).transpose()?.unwrap_or(quic_bind.port());
        Ok(Self {
            host,
            handle_domain,
            certs,
            key,
            https_bind: addr("CONNECT_HTTPS", "0.0.0.0:443")?,
            quic_bind,
            quic_port,
            db: var("CONNECT_DB").unwrap_or_else(|| "/data/connect.db".into()).into(),
            operator: var("CONNECT_OPERATOR").unwrap_or_default(),
            policy_url: var("CONNECT_POLICY_URL").unwrap_or_default(),
            download_url: var("CONNECT_DOWNLOAD_URL")
                .unwrap_or_else(|| "https://github.com/hyprlab/flaq/releases".into()),
            probe_private: var("CONNECT_PROBE_PRIVATE").is_some_and(|v| v == "1"),
            trust_proxy: var("CONNECT_TRUST_PROXY").is_some_and(|v| v == "1"),
        })
    }
}
