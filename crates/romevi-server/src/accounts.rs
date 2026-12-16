// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::path::Path; use crate::names::Rules; use crate::ticket::Key; // B-c stub
pub(crate) mod moderation; // B-c stub
const TRANSPORT_SECRET: &str = "transport_secret";
const PORTAL_KEYS: &str = "portal_keys";
#[derive(Clone, Debug, PartialEq, Eq)] pub struct Profile { pub id: u64, pub name: String, pub account: String, pub first_seen: u64, pub last_seen: u64 } // B-c §1.2 Profile
pub struct Store { _b_c: () } // B-c §1.4 Store
impl Store { // B-c stub
    pub fn open(path: &Path, rules: Rules) -> anyhow::Result<Self> { todo!("B-c §1.5 open") }
    #[cfg(test)] pub(crate) fn in_memory() -> Self { todo!("B-c §1.6 in_memory") }
    pub fn ticket_key(&self) -> anyhow::Result<Key> { todo!("B-c §1.9 ticket_key") }
    pub fn transport_secret(&self) -> anyhow::Result<[u8; 32]> { todo!("B-c §1.11 transport_secret") }
    pub fn portal_keys(&self) -> anyhow::Result<Option<Vec<u8>>> { todo!("B-c §1.12 portal_keys") }
    pub fn save_portal_keys(&self, json: &[u8]) -> anyhow::Result<()> { todo!("B-c §1.13 save_portal_keys") }
    pub fn sign_in(&self, account: &str, display_name: &str, now: u64) -> anyhow::Result<Profile> { todo!("B-c §1.14 sign_in") }
    pub fn profile(&self, id: u64) -> anyhow::Result<Option<Profile>> { todo!("B-c §1.15 profile") }
    pub fn profiles(&self) -> anyhow::Result<Vec<Profile>> { todo!("B-c §1.17 profiles") }
} // B-c stub
/// The profile id of a portal account: the same on every server, top bit set.
pub fn profile_id(account: &str) -> u64 {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!("romevi-account:{account}").as_bytes());
    u64::from_be_bytes(digest[..8].try_into().expect("8 bytes")) | (1 << 63)
}
