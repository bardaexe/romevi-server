// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::{Shared, accounts::moderation::Reason}; use romevi_session::Error; use std::{collections::BTreeMap, sync::Mutex}; // B-c stub
#[derive(Clone, Copy)] pub(super) enum Removal { Kick, Ban, Story } // B-c §8.1 Removal
#[derive(Default)] pub(super) struct Pending(Mutex<BTreeMap<u64, Removal>>); // B-c §8.2 Pending
impl Pending { // B-c stub
    pub(super) fn take(&self, connection: u64) -> Option<Error> { todo!("B-c §8.2 take") }
    /// Tell the connection why its seat is gone, on its next request (if one comes before the
    /// connection is closed with the same reason).
    pub(super) fn remove(&self, connection: u64, removal: Removal) {
        if let Ok(mut pending) = self.0.lock() {
            pending.insert(connection, removal);
        }
    }
    pub(super) fn forget(&self, connection: u64) { todo!("B-c §8.2 forget") }
} // B-c stub
pub(super) struct Command { pub source: u64, pub connection: u64, pub action: Action } // B-c §8.3 Command
pub(super) enum Action { Remove { target: u64, connection: u64, removal: Removal, reason: Reason }, Unban { account: u64 } } // B-c §8.4 Action
/// The server's own commands a player may run (`player:RunCommand(line)`), with the ACE.
pub(crate) const PLAYER_COMMANDS: [&str; 3] = ["kick", "ban", "unban"];
pub(super) fn parse(line: &str, source: u64, connections: &BTreeMap<u64, u64>) -> Option<Result<Command, &'static str>> { todo!("B-c §8.5 parse") }
impl Shared { pub(super) fn moderate(&self, command: Command) -> anyhow::Result<String> { todo!("B-c §8.6 moderate") } }
