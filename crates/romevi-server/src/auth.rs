// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::accounts::Store; // B-c stub
pub mod portal;
pub use portal::PortalKeys;
pub struct Auth { portal: PortalKeys, server_key: std::sync::OnceLock<String> } // B-c §4.3 Auth
impl Auth { // B-c stub
    pub fn new(store: Store, portal: PortalKeys) -> anyhow::Result<Self> { todo!("B-c §4.4 Auth::new") }
    /// The server's key (its fingerprint, 64 hex): a join ticket whose `key` claim names
    /// another is refused (`ERROR audience`). Set once, by the server it signs players in to.
    pub fn set_server_key(&self, key: &str) {
        let _ = self.server_key.set(key.to_ascii_lowercase());
    }

    pub fn store(&self) -> &Store { todo!("B-c §4.5 Auth::store") }
    /// The portal players sign in with.
    pub fn portal(&self) -> &str {
        self.portal.issuer()
    }

    pub fn public_key(&self) -> String { todo!("B-c §4.6 public_key") }
    pub fn answer(&self, frame: &str) -> String { todo!("B-c §4.8 answer") }
} // B-c stub
