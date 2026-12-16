// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who the client trusts: one pinned server key, or any key on a loopback address.
//!
//! A server's identity is its key's **fingerprint**: SHA-256 of the certificate's
//! SubjectPublicKeyInfo. Certificate dates and names are never checked; the key is. The verifier
//! compares the fingerprint with the pin in constant time and still checks the TLS 1.3
//! CertificateVerify signature, without which a pin proves nothing.

use std::{
    fmt,
    str::FromStr,
    sync::{Arc, Mutex, OnceLock},
};

use rustls::{
    CertificateError, DigitallySignedStruct, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::CryptoProvider,
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use sha2::{Digest, Sha256};

/// The length of a fingerprint's text: two hex digits a byte.
const FINGERPRINT_TEXT_LEN: usize = 64;

/// SHA-256 of a server certificate's SubjectPublicKeyInfo: the server's identity.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint([u8; 32]);

impl Fingerprint {
    /// A fingerprint from its 32 bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The 32 bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The fingerprint of a DER-encoded SubjectPublicKeyInfo (outer SEQUENCE included).
    pub fn of_public_key_info(spki: &[u8]) -> Self {
        Self(Sha256::digest(spki).into())
    }

    /// The fingerprint of a DER-encoded X.509 certificate, or `None` if it does not parse.
    pub fn of_certificate(der: &[u8]) -> Option<Self> {
        let der = CertificateDer::from(der);
        let cert = webpki::EndEntityCert::try_from(&der).ok()?;
        Some(Self::of_public_key_info(
            cert.subject_public_key_info().as_ref(),
        ))
    }

    /// Equal, in time that does not depend on where the bytes differ.
    pub fn matches(&self, other: &Fingerprint) -> bool {
        let mut difference = 0u8;
        for (a, b) in self.0.iter().zip(other.0.iter()) {
            difference |= a ^ b;
        }
        std::hint::black_box(difference) == 0
    }
}

impl From<[u8; 32]> for Fingerprint {
    fn from(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

/// 64 lowercase hex digits.
impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut text = String::with_capacity(FINGERPRINT_TEXT_LEN);
        push_hex(&mut text, &self.0);
        f.write_str(&text)
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fingerprint({self})")
    }
}

/// The text is not 64 hex digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadFingerprint;

impl fmt::Display for BadFingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a server key is 64 hex digits")
    }
}

impl std::error::Error for BadFingerprint {}

impl FromStr for Fingerprint {
    type Err = BadFingerprint;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.as_bytes();
        if text.len() != FINGERPRINT_TEXT_LEN {
            return Err(BadFingerprint);
        }
        let mut bytes = [0u8; 32];
        for (byte, pair) in bytes.iter_mut().zip(text.as_chunks::<2>().0) {
            let high = hex_value(pair[0]).ok_or(BadFingerprint)?;
            let low = hex_value(pair[1]).ok_or(BadFingerprint)?;
            *byte = (high << 4) | low;
        }
        Ok(Self(bytes))
    }
}

fn hex_value(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        b'A'..=b'F' => Some(digit - b'A' + 10),
        _ => None,
    }
}

pub(crate) fn push_hex(text: &mut String, bytes: &[u8]) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    for byte in bytes {
        text.push(DIGITS[usize::from(byte >> 4)] as char);
        text.push(DIGITS[usize::from(byte & 15)] as char);
    }
}

/// What a client accepts as the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    /// Only this server key. What the game always uses, and the launcher and the portal for a
    /// known server.
    Key(Fingerprint),
    /// Any key, loopback addresses only; the key seen is returned by
    /// [`Connection::server_key`](crate::Connection::server_key). A non-loopback address is
    /// refused before any packet is sent.
    Loopback,
}

/// The crypto provider of both sides: aws-lc-rs, already linked through `ureq`.
pub(crate) fn provider() -> Arc<CryptoProvider> {
    static PROVIDER: OnceLock<Arc<CryptoProvider>> = OnceLock::new();
    PROVIDER
        .get_or_init(|| Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .clone()
}

/// What one handshake's verifier saw.
#[derive(Debug, Default)]
pub(crate) struct Seen {
    /// The key the server presented, once its signature checked out.
    pub(crate) key: Option<Fingerprint>,
    /// The verifier refused the server (wrong key, bad signature, unreadable certificate).
    pub(crate) refused: bool,
}

/// The `rustls` verifier: pin (or loopback) plus the CertificateVerify signature.
#[derive(Debug)]
pub(crate) struct Verifier {
    trust: Trust,
    provider: Arc<CryptoProvider>,
    seen: Arc<Mutex<Seen>>,
}

impl Verifier {
    pub(crate) fn new(trust: Trust, seen: Arc<Mutex<Seen>>) -> Self {
        Self {
            trust,
            provider: provider(),
            seen,
        }
    }

    fn refuse(&self) -> rustls::Error {
        self.seen
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .refused = true;
        rustls::Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure)
    }
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let Some(key) = Fingerprint::of_certificate(end_entity) else {
            return Err(self.refuse());
        };
        if let Trust::Key(pin) = self.trust
            && !pin.matches(&key)
        {
            return Err(self.refuse());
        }
        // Recorded now, but only reported once the handshake (and so the signature) succeeded.
        self.seen
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .key = Some(key);
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        // QUIC is TLS 1.3 only.
        Err(self.refuse())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
        .map_err(|_| self.refuse())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// The client's TLS configuration for one connection: TLS 1.3, the ALPN, no SNI, no session
/// resumption and no early data.
pub(crate) fn client_tls(
    trust: Trust,
    alpn: &[u8],
    keylog: Option<&std::path::Path>,
    seen: Arc<Mutex<Seen>>,
) -> Result<rustls::ClientConfig, rustls::Error> {
    let mut tls = rustls::ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Verifier::new(trust, seen)))
        .with_no_client_auth();
    tls.alpn_protocols = vec![alpn.to_vec()];
    tls.enable_sni = false;
    tls.enable_early_data = false;
    tls.resumption = rustls::client::Resumption::disabled();
    if let Some(path) = keylog {
        tls.key_log = crate::keylog::KeyLogFile::open(path);
    }
    Ok(tls)
}

#[cfg(all(test, feature = "server"))]
mod tests;
