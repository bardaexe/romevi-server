// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The sealed lines of a lease stream, and the hex they travel in.
use chacha20poly1305::aead::Aead;
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use romevi_session::Error;
use serde_json::Value;

/// The longest hex field taken.
pub(crate) const MAX_HEX: usize = 6144;

/// `reply` sealed under a fresh nonce: the `LEASE` line.
pub(crate) fn seal(cipher: &ChaCha20Poly1305, reply: &Value) -> Result<String, Error> {
    let text = serde_json::to_vec(reply).map_err(|_| Error::Launcher)?;
    let nonce = random::<{ crate::identity::auth::NONCE_LEN }>()?;
    cipher
        .encrypt(&Nonce::from(nonce), text.as_slice())
        .map(|sealed| format!("LEASE {} {}", hex(&nonce), hex(&sealed)))
        .map_err(|_| Error::Launcher)
}

/// `N` bytes from the operating system's random source.
pub(crate) fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|_| Error::Launcher)?;
    Ok(bytes)
}

/// Lowercase hex.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Hex (either case) to bytes.
pub(crate) fn decode(text: &str) -> Result<Vec<u8>, Error> {
    if text.len() > MAX_HEX || !text.len().is_multiple_of(2) {
        return Err(Error::Launcher);
    }
    let (pairs, _) = text.as_bytes().as_chunks::<2>();
    pairs
        .iter()
        .map(|&[high, low]| {
            let (high, low) = digit(high).zip(digit(low)).ok_or(Error::Launcher)?;
            Ok((high << 4) | low)
        })
        .collect()
}

fn digit(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(16).map(|value| value as u8)
}
