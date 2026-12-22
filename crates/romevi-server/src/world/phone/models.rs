// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The phone each player takes out (`player.Phone:SetModel`). The game picks one of its phones
//! ([`romevi_session::phone::MODELS`]) for the player, another nearly each time; a resource
//! may keep one for them. The server keeps it with the player's phone and the resource that
//! set it, and tells every game (`Order::PhoneModels`): the player's own game gives them that
//! phone, the others' games put it in their copy's hand.
//!
//! A game hears every player's once it said what its phone can do (at the start of each
//! connection), and one player's when it changes: set, cleared, its resource stopped or the
//! player left.

use romevi_session::Order;
use romevi_session::order::PhoneModels;
use romevi_session::phone;

use super::registry::Phone;
use super::{INVALID, Refused, Registry};

/// The most players one order carries: an entry is under 50 bytes of text, so an order stays
/// well under a packet's limit.
pub(super) const MODELS_PER_ORDER: usize = 256;

/// A phone a resource keeps for a player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Kept {
    pub(super) model: u64,
    pub(super) resource: String,
}

fn order(players: Vec<(u64, u64)>) -> Order {
    Order::PhoneModels(PhoneModels { players })
}

impl Registry {
    /// `resource` keeps `model` for `player` (none: the game picks again). `INVALID` for a model
    /// that is not one of the game's phones; nothing changes then.
    pub(crate) fn set_model(
        &mut self,
        player: u64,
        resource: &str,
        model: Option<u64>,
    ) -> Result<(), Refused> {
        if model.is_some_and(|model| !phone::is_model(model)) {
            return Err(INVALID);
        }
        let phone = self.phone(player)?;
        let before = phone.model.as_ref().map(|kept| kept.model);
        phone.model = model.map(|model| Kept {
            model,
            resource: resource.to_owned(),
        });
        if before != model {
            self.tell_model(player, model.unwrap_or(0));
        }
        Ok(())
    }

    /// The phone kept for `player`; none when the game picks it (or they are not here).
    pub(crate) fn model(&self, player: u64) -> Option<u64> {
        self.phones
            .get(&player)
            .and_then(|phone| phone.model.as_ref())
            .map(|kept| kept.model)
    }

    /// Every game that heard the models already hears `player`'s is `model` now (0: none).
    pub(super) fn tell_model(&mut self, player: u64, model: u64) {
        for (&to, phone) in &self.phones {
            if phone.models_sent {
                self.out.push((to, order(vec![(player, model)])));
            }
        }
    }

    /// Resource `name` stopped: the phones it kept go back to the game's pick.
    pub(super) fn models_stopped(&mut self, name: &str) {
        let freed: Vec<u64> = self
            .phones
            .iter_mut()
            .filter(|(_, phone)| {
                phone
                    .model
                    .as_ref()
                    .is_some_and(|kept| kept.resource == name)
            })
            .map(|(&player, phone)| {
                phone.model = None;
                player
            })
            .collect();
        for player in freed {
            self.tell_model(player, 0);
        }
    }

    /// Player `left`'s phone, just forgotten: the others' games hear it went.
    pub(super) fn model_left(&mut self, left: u64, phone: Option<Phone>) {
        if phone.is_some_and(|phone| phone.model.is_some()) {
            self.tell_model(left, 0);
        }
    }

    /// Every player's kept phone to each game that said what its phone can do since it
    /// connected, as few orders as fit.
    pub(super) fn flush_models(&mut self) {
        let all: Vec<(u64, u64)> = self
            .phones
            .iter()
            .filter_map(|(&player, phone)| phone.model.as_ref().map(|kept| (player, kept.model)))
            .collect();
        for (&to, phone) in &mut self.phones {
            if phone.models_sent || phone.support.is_none() {
                continue;
            }
            phone.models_sent = true;
            for chunk in all.chunks(MODELS_PER_ORDER) {
                self.out.push((to, order(chunk.to_vec())));
            }
        }
    }
}
