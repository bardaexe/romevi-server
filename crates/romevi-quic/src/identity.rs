// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's identity: an Ed25519 key and a self-signed certificate made from it at each
//! start. Only the key matters (its [`Fingerprint`]); dates and names are never checked.

use std::{fmt, sync::Arc};

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

use crate::trust::{Fingerprint, provider};

/// A server's certificate and private key.
pub struct Identity {
    pub(crate) certificate: CertificateDer<'static>,
    pub(crate) key: PrivatePkcs8KeyDer<'static>,
    fingerprint: Fingerprint,
}

/// The identity could not be made or used.
#[derive(Debug)]
pub struct IdentityError(String);

impl fmt::Display for IdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "server identity: {}", self.0)
    }
}

impl std::error::Error for IdentityError {}

impl Identity {
    /// The identity of an Ed25519 key given by its 32-byte seed (the server keeps the seed).
    /// The same seed always gives the same fingerprint.
    #[cfg(feature = "server")]
    pub fn from_seed(seed: &[u8; 32]) -> Result<Self, IdentityError> {
        let key = ed25519_pkcs8(seed);
        let pair = rcgen::KeyPair::from_pkcs8_der_and_sign_algo(&key, &rcgen::PKCS_ED25519)
            .map_err(|error| IdentityError(error.to_string()))?;
        let params = rcgen::CertificateParams::new(vec![crate::config::SERVER_NAME.to_owned()])
            .map_err(|error| IdentityError(error.to_string()))?;
        let certificate = params
            .self_signed(&pair)
            .map_err(|error| IdentityError(error.to_string()))?;
        Self::from_parts(certificate.der().to_vec(), key.secret_pkcs8_der().to_vec())
    }

    /// An identity from a DER certificate and its PKCS#8 private key.
    pub fn from_parts(certificate: Vec<u8>, pkcs8_key: Vec<u8>) -> Result<Self, IdentityError> {
        let fingerprint = Fingerprint::of_certificate(&certificate)
            .ok_or_else(|| IdentityError("the certificate does not parse".into()))?;
        let key = PrivatePkcs8KeyDer::from(pkcs8_key);
        provider()
            .key_provider
            .load_private_key(PrivateKeyDer::Pkcs8(key.clone_key()))
            .map_err(|error| IdentityError(error.to_string()))?;
        Ok(Self {
            certificate: CertificateDer::from(certificate),
            key,
            fingerprint,
        })
    }

    /// SHA-256 of the certificate's SubjectPublicKeyInfo.
    pub fn fingerprint(&self) -> Fingerprint {
        self.fingerprint
    }

    /// The DER certificate.
    pub fn certificate(&self) -> &[u8] {
        &self.certificate
    }

    /// The server's TLS configuration: TLS 1.3, the ALPN, no session tickets, no early data.
    pub(crate) fn server_tls(
        &self,
        alpn: &[u8],
        keylog: Option<&std::path::Path>,
    ) -> Result<rustls::ServerConfig, IdentityError> {
        let mut tls = rustls::ServerConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|error| IdentityError(error.to_string()))?
            .with_no_client_auth()
            .with_single_cert(
                vec![self.certificate.clone()],
                PrivateKeyDer::Pkcs8(self.key.clone_key()),
            )
            .map_err(|error| IdentityError(error.to_string()))?;
        tls.alpn_protocols = vec![alpn.to_vec()];
        tls.max_early_data_size = 0;
        tls.send_tls13_tickets = 0;
        tls.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});
        if let Some(path) = keylog {
            tls.key_log = crate::keylog::KeyLogFile::open(path);
        }
        Ok(tls)
    }
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Identity")
            .field("fingerprint", &self.fingerprint)
            .finish_non_exhaustive()
    }
}

/// The PKCS#8 v1 document of an Ed25519 seed (RFC 8410).
#[cfg(feature = "server")]
fn ed25519_pkcs8(seed: &[u8; 32]) -> PrivatePkcs8KeyDer<'static> {
    const PREFIX: [u8; 16] = [
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];
    let mut der = Vec::with_capacity(PREFIX.len() + seed.len());
    der.extend_from_slice(&PREFIX);
    der.extend_from_slice(seed);
    PrivatePkcs8KeyDer::from(der)
}
