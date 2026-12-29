// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The encryption of an RCON connection: TLS 1.3 alone, with a certificate made for this run.
use crate::identity::rcon_password::Bytes;
use rustls::{
    ServerConfig,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
};
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// The name in the certificate. Nobody checks it: the proofs are over the certificate itself.
const NAME: &str = "romevi-rcon";

/// How this run encrypts, and the hash of its certificate that the proofs are over.
pub(super) struct Identity {
    pub(super) config: Arc<ServerConfig>,
    pub(super) certificate: Bytes,
}

/// A new key and certificate. ECDSA with P-256, which every TLS library takes.
pub(super) fn identity() -> anyhow::Result<Identity> {
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?;
    let certificate = rcgen::CertificateParams::new(vec![NAME.to_owned()])?.self_signed(&key)?;
    let certificate = CertificateDer::from(certificate.der().to_vec());
    let hash = hash(&certificate);
    let key = PrivatePkcs8KeyDer::from(key.serialize_der());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key.into())?;
    // Every connection proves the password anew: nothing is resumed.
    config.send_tls13_tickets = 0;
    config.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});
    Ok(Identity {
        config: Arc::new(config),
        certificate: hash,
    })
}

/// SHA-256 of a certificate's DER form.
pub(super) fn hash(certificate: &CertificateDer<'_>) -> Bytes {
    Sha256::digest(certificate).into()
}
