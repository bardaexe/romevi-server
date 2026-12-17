// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players as the server last told the runtime.

use super::*;
use std::sync::Arc;

/// A player as the server lists them for scripts.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptPlayer {
    /// Their id in the session.
    pub id: u64,
    /// Their in-game name.
    pub name: String,
    /// `romevi:<profile id>`, when known.
    pub identifier: Option<String>,
    /// Where the server last accepted them; none until they have a pose.
    pub coords: Option<[f32; 3]>,
    /// Whether their accepted motion is dead; none until they have a pose.
    pub dead: Option<bool>,
    /// A member of `group.admin`.
    pub admin: bool,
    /// The portal account they signed in with.
    pub account: Option<String>,
    /// Health as the server keeps it, in game units; none until their game reported it.
    pub health: Option<f32>,
}

impl ScriptPlayer {
    /// What `player:GetIdentifiers()` returns: `account:<portal id>`, then `romevi:<profile>`.
    /// The account comes first: the one to save data under.
    pub fn identifiers(&self) -> Vec<String> {
        self.account
            .iter()
            .map(|account| format!("account:{account}"))
            .chain(self.identifier.iter().cloned())
            .collect()
    }
}

impl Runtime {
    /// The players who are here, for every running resource and those that start later. A
    /// player who left takes the presence resources set for them along.
    pub fn set_players(&self, players: &[ScriptPlayer]) {
        self.share_players(Arc::from(players));
    }

    /// [`Runtime::set_players`] with a list made once: the runtime and every resource keep
    /// the same one, none a copy.
    pub fn share_players(&self, players: Arc<[ScriptPlayer]>) {
        if let Ok(mut kept) = self.players.lock() {
            *kept = Arc::clone(&players);
        }
        for resource in self.resources.values() {
            let Ok(mut state) = resource.state.lock() else {
                continue;
            };
            state.players = Arc::clone(&players);
            state.presence.retain(|target, _| {
                *target == crate::presence::EVERYONE
                    || players
                        .iter()
                        .any(|player| i64::try_from(player.id).is_ok_and(|id| id == *target))
            });
        }
    }

    /// The Discord presence the running resources set for `player`: everyone's first, then the
    /// player's own, each across resources in name order. None when they set nothing.
    pub fn presence(&self, player: u64) -> Option<crate::Presence> {
        let player = i64::try_from(player).ok()?;
        let mut merged = crate::Presence::default();
        for target in [crate::presence::EVERYONE, player] {
            for resource in self.resources.values() {
                if let Ok(state) = resource.state.lock()
                    && let Some(layer) = state.presence.get(&target)
                {
                    merged.overlay(layer);
                }
            }
        }
        (!merged.is_empty()).then_some(merged)
    }
}
