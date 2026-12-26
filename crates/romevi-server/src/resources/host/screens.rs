// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game models' screens players use (`crate::world::screens`): a game's report checked
//! against what the host knows (the resource runs and has pages in the world, where the
//! player is), the hooks fired, and a transfer refused while a screen is open.

use std::time::Instant;

use super::Host;
use crate::resources::api::player::screens;
use crate::world::money::{Cause, Proposal};
use crate::world::screens::{Facts, Screen, Stand, Used};

impl Host {
    /// `source`'s game said its player uses (`on`) or stopped using a screen with
    /// `resource`'s page on the prop of `model` at `position`.
    pub(super) fn screen_used(
        &mut self,
        source: u64,
        resource: String,
        model: u64,
        position: [f32; 3],
        on: bool,
    ) {
        let has_pages = self.running(&resource)
            && self.bundles.iter().any(|bundle| {
                bundle.info.name == resource && !bundle.manifest.dui_pages.is_empty()
            });
        let facts = Facts {
            has_pages,
            player: self.stand(source),
        };
        let used = Used {
            screen: Screen {
                resource,
                model,
                position,
            },
            on,
        };
        if !screens::used(&self.book, source, used, facts, Instant::now()) {
            debug!(
                "player",
                "#{source}'s game said a screen {}; not taken (not open, too far, dead, or no pages in the world)",
                if on { "is open" } else { "closed" }
            );
        }
        self.screens_outgoing();
    }

    /// How the server has player `id`: where, and whether dead.
    fn stand(&self, id: u64) -> Stand {
        let player = self.players.get(&id);
        Stand {
            at: player.and_then(|player| player.coords),
            dead: player.and_then(|player| player.dead) == Some(true),
        }
    }

    /// The screens' hooks fired (those that are over closed first). Whether there were any.
    pub(super) fn screens_outgoing(&mut self) -> bool {
        let fired = screens::fired(&self.book, Instant::now(), |id| self.stand(id));
        let any = !fired.is_empty();
        for fired in fired {
            let (hook, args) = fired.hook();
            self.runtime.fire(hook, &args);
        }
        any
    }

    /// Whether `proposal` is a transfer its player's game made while a page has their screen:
    /// then it is refused without asking the resources, logged once a visit.
    pub(super) fn screen_refuses(&self, proposal: &Proposal) -> bool {
        if proposal.cause != Cause::Transfer {
            return false;
        }
        let (refused, first) =
            screens::refuses_transfer(&self.book, proposal.player, Instant::now(), |id| {
                self.stand(id)
            });
        if first {
            info!(
                "money",
                "#{}'s game made a transfer while a resource's page has their screen: refused",
                proposal.player
            );
        }
        refused
    }
}
