// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Spawning a player: a resource names the place (`player:Spawn`), the player's game puts them
//! there and answers with the spawn's one-time token, and only then does the server show them.
//! The order goes to the game only once it is in free roam (the server's world): a game still in
//! its story would be moved on by the story, and its answer would not count.
use romevi_session::{Error, Transform, resource::Event};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
/// Sent to the player's game: `{ x, y, z, heading }` and the token to answer with.
pub(super) const SPAWN: &str = "romevi:spawn";
/// The player's game answers with the token once it has put the player there.
pub(super) const SPAWNED: &str = "romevi:spawned";
/// To the player and to server resources, once the server shows the player.
pub(super) const PLAYER_SPAWNED: &str = "romevi:playerSpawned";

#[derive(Clone, Debug)] pub(super) struct Prepared; // B-f §4.2 Prepared
#[derive(Default)] pub(super) struct Entries; // B-f §4.4 Entries
impl Entries { // B-f stub
    pub fn send(&mut self, id: u64, now: Instant) -> Option<Event> { todo!("B-f §4.8 send") }
} // B-f stub
