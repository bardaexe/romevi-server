// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Cuffs (`player:SetCuffed`): each resource asks for a player to be cuffed or lets them go, and
//! the player is cuffed while any running resource asks. The asks are kept with the seat
//! (`Seat::cuffed_by`), through spawns and a `RESUME`; the condition's cuff bit
//! ([`player_flag::CUFFED`]) follows them, and their game alone is ordered (`Order::Condition`)
//! when the bit changes. A resource that stops takes its asks back.
use romevi_session::PlayerId;
use romevi_session::entity::player_flag;
use romevi_session::order::{Condition, Order};

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::roster::Seat;

/// The condition bits of `seat` with the cuff bit as its asks say; `None` when that is no change.
fn cuff_bits<L>(seat: &Seat<L>) -> Option<u8> {
    let flags = if seat.cuffed_by.is_empty() {
        seat.condition & !player_flag::CUFFED
    } else {
        seat.condition | player_flag::CUFFED
    };
    (flags != seat.condition).then_some(flags)
}

impl<L> World<L> {
    /// Resource `resource` asks for player `id` to be cuffed (`on`) or takes its ask back. Their
    /// game alone is ordered, and only when whether they are cuffed changed. Refused for a player
    /// not seated; a seat in its grace keeps the ask, and its game hears it when its push stream
    /// opens again.
    pub(crate) fn set_player_cuffed(
        &mut self,
        id: PlayerId,
        resource: &str,
        on: bool,
    ) -> Result<Decisions, &'static str> {
        let seat = self.seats.get_mut(&id).ok_or("no such player")?;
        if on {
            seat.cuffed_by.insert(resource.to_owned());
        } else {
            seat.cuffed_by.remove(resource);
        }
        let mut decisions = Decisions::default();
        if let Some(flags) = cuff_bits(seat) {
            seat.condition = flags;
            decisions.order([id], &Order::Condition(Condition { flags }));
        }
        Ok(decisions)
    }

    /// Whether any resource keeps player `id` cuffed; false for a player not here.
    pub(crate) fn player_cuffed(&self, id: PlayerId) -> bool {
        self.player_condition(id) & player_flag::CUFFED != 0
    }

    /// Resource `resource` stopped: its asks go, and each player no other resource keeps cuffed
    /// is let go.
    pub(crate) fn cuffs_stopped(&mut self, resource: &str, decisions: &mut Decisions) {
        for (id, seat) in &mut self.seats {
            if !seat.cuffed_by.remove(resource) {
                continue;
            }
            if let Some(flags) = cuff_bits(seat) {
                seat.condition = flags;
                decisions.order([*id], &Order::Condition(Condition { flags }));
            }
        }
    }
}
