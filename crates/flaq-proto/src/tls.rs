//! TLS 1.3 for QUIC as docs/CONNECT.md#the-connection has it: a server's
//! certificate is self-signed with its own key, and an app accepts it only
//! when the key in it is the one pinned, with no certificate authority. A
//! Connect has an ordinary certificate-authority certificate, which a gate
//! checks against the web's roots.

use std::sync::Arc;

use p256::SecretKey;
use p256::pkcs8::EncodePrivateKey;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, DistinguishedName, Error, SignatureScheme};

use crate::{Refused, Result};

/// The one crypto provider every Flaq program uses.
pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

/// The server's certificate, made fresh from its key: nothing in it but the
/// key matters, so nothing needs keeping.
pub fn certificate(key: &SecretKey) -> (CertificateDer<'static>, PrivateKeyDer<'static>) {
    let der = key.to_pkcs8_der().expect("P-256 keys encode").as_bytes().to_vec();
    let pair = rcgen::KeyPair::try_from(der.as_slice()).expect("rcgen reads a P-256 PKCS #8 key");
    let params = rcgen::CertificateParams::new(vec!["flaq".to_owned()]).expect("a plain name");
    let cert = params.self_signed(&pair).expect("a self-signed certificate");
    (cert.der().clone(), PrivatePkcs8KeyDer::from(der).into())
}

/// The SPKI DER of the key a certificate carries.
pub fn spki_of(cert: &[u8]) -> Result<Vec<u8>> {
    let (_, parsed) = x509_parser::parse_x509_certificate(cert).map_err(|_| Refused::Malformed("certificate"))?;
    Ok(parsed.public_key().raw.to_vec())
}

/// When a certificate stops being valid, in seconds since 1970.
pub fn not_after(cert: &[u8]) -> Option<i64> {
    let (_, parsed) = x509_parser::parse_x509_certificate(cert).ok()?;
    Some(parsed.validity().not_after.timestamp())
}

/// Accepts exactly one key, whatever the certificate around it says.
#[derive(Debug)]
pub struct Pinned {
    spki: Vec<u8>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl Pinned {
    pub fn new(spki: Vec<u8>) -> Arc<Self> {
        Arc::new(Self { spki, algorithms: provider().signature_verification_algorithms })
    }
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, Error> {
        match spki_of(end_entity) {
            Ok(found) if found == self.spki => Ok(ServerCertVerified::assertion()),
            _ => Err(Error::General("not the server's pinned key".into())),
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.3 only".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }

    fn root_hint_subjects(&self) -> Option<&[DistinguishedName]> {
        None
    }
}

fn client(verifier: Arc<dyn ServerCertVerifier>, alpn: &[u8]) -> rustls::ClientConfig {
    let mut config = rustls::ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("TLS 1.3 is supported")
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    config.alpn_protocols = vec![alpn.to_vec()];
    config
}

/// For reaching a server whose key is `spki`.
pub fn pinned_client(spki: Vec<u8>, alpn: &[u8]) -> rustls::ClientConfig {
    client(Pinned::new(spki), alpn)
}

/// Roots to trust besides the web's: the PEM file FLAQ_CONNECT_ROOTS names,
/// for a development Connect with a certificate of its own.
pub fn extra_roots() -> Vec<CertificateDer<'static>> {
    use rustls::pki_types::pem::PemObject;
    let Some(pem) = std::env::var("FLAQ_CONNECT_ROOTS").ok().and_then(|p| std::fs::read(p).ok()) else {
        return Vec::new();
    };
    CertificateDer::pem_slice_iter(&pem).filter_map(std::result::Result::ok).collect()
}

/// For reaching a Connect: the web's certificate authorities, and any
/// extra roots (a development Connect's own).
pub fn web_client(extra_roots: &[CertificateDer<'static>], alpn: &[u8]) -> rustls::ClientConfig {
    let mut roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    for root in extra_roots {
        let _ = roots.add(root.clone());
    }
    let verifier = rustls::client::WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider())
        .build()
        .expect("the roots make a verifier");
    client(verifier, alpn)
}

/// A server's side, with `alpn`: its certificate first, then the rest of
/// its chain, which a certificate authority's intermediates must be in for
/// a client to trust it.
pub fn server(
    chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
    alpn: &[&[u8]],
) -> rustls::ServerConfig {
    let mut config = rustls::ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("TLS 1.3 is supported")
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .expect("the certificate and its key match");
    config.alpn_protocols = alpn.iter().map(|a| a.to_vec()).collect();
    config
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{b64d, new_key, spki};

    #[test]
    fn a_certificate_carries_its_key_and_the_pin_holds_only_that_key() {
        let key = new_key();
        let (cert, _) = certificate(&key);
        let ours = b64d(&spki(&key.public_key())).unwrap();
        assert_eq!(spki_of(&cert).unwrap(), ours);
        let name = ServerName::try_from("flaq").unwrap();
        let pinned = Pinned::new(ours);
        assert!(pinned.verify_server_cert(&cert, &[], &name, &[], UnixTime::now()).is_ok());
        let (other, _) = certificate(&new_key());
        assert!(pinned.verify_server_cert(&other, &[], &name, &[], UnixTime::now()).is_err());
        assert!(not_after(&cert).is_some_and(|t| t > 0) && not_after(b"not a certificate").is_none());
    }

    /// TLS between a client trusting only `root` and a server sending `chain`.
    fn handshake(
        root: &CertificateDer<'static>,
        chain: Vec<CertificateDer<'static>>,
        key: PrivateKeyDer<'static>,
    ) -> bool {
        let server_config = Arc::new(server(chain, key, &[b"t"]));
        let client_config = Arc::new(web_client(std::slice::from_ref(root), b"t"));
        let name = ServerName::try_from("connect.test").unwrap();
        let mut c = rustls::ClientConnection::new(client_config, name).unwrap();
        let mut s = rustls::ServerConnection::new(server_config).unwrap();
        let mut wire = Vec::new();
        for _ in 0..10 {
            if !c.is_handshaking() && !s.is_handshaking() {
                return true;
            }
            wire.clear();
            c.write_tls(&mut wire).unwrap();
            s.read_tls(&mut wire.as_slice()).unwrap();
            if s.process_new_packets().is_err() {
                return false;
            }
            wire.clear();
            s.write_tls(&mut wire).unwrap();
            c.read_tls(&mut wire.as_slice()).unwrap();
            if c.process_new_packets().is_err() {
                return false;
            }
        }
        false
    }

    #[test]
    fn a_server_sends_its_whole_chain_so_a_certificate_from_an_intermediate_is_trusted() {
        use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair};
        let authority = |name: &str| {
            let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
            params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
            params.distinguished_name.push(DnType::CommonName, name);
            params
        };
        let (root_key, middle_key, leaf_key) =
            (KeyPair::generate().unwrap(), KeyPair::generate().unwrap(), KeyPair::generate().unwrap());
        let (root_params, middle_params) = (authority("root"), authority("intermediate"));
        let root = root_params.self_signed(&root_key).unwrap();
        let middle = middle_params.signed_by(&middle_key, &Issuer::from_params(&root_params, &root_key)).unwrap();
        let leaf = CertificateParams::new(vec!["connect.test".to_owned()])
            .unwrap()
            .signed_by(&leaf_key, &Issuer::from_params(&middle_params, &middle_key))
            .unwrap();
        let key = || PrivateKeyDer::from(PrivatePkcs8KeyDer::from(leaf_key.serialize_der()));
        assert!(handshake(root.der(), vec![leaf.der().clone(), middle.der().clone()], key()));
        assert!(!handshake(root.der(), vec![leaf.der().clone()], key()), "without the intermediate, no trust");
    }
}
