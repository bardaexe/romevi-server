// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A fill-up at one of the game's gas stations (`world::rules::vehicles::fill_up`), paid. The
//! server's own price for it goes the way every change of money goes that a player's game began: put
//! to the resources (`Player.OnMoneyChanging`, cause `purchase`), then taken or refused. The tank
//! follows the money: refused, the server's level goes back into it; paid, it rises and the
//! resources hear of it (`Vehicle.OnFilledUp`).
//!
//! It is free when the server keeps no money or the player has no account here: there is then no
//! balance to take from.
use romevi_session::PlayerId;

use crate::app::{Hub, Requester};
use crate::world::money::{Cause, FillUp, Proposal, account_key};
use crate::world::rules::vehicles::fill_up::{Judged, Pumps};

/// The place type whose switch lets a fill-up at a pump count.
const GAS_STATIONS: &str = "gas_stations";

impl Hub {
    /// `member`'s game says that its player filled up `vehicle` to `level`.
    pub(crate) fn filled_up(&self, member: &Requester, (vehicle, level): (u32, f32)) {
        let money = self.money_settings();
        let features = self.features_for(member.id);
        let pumps = Pumps {
            open: features.switch(GAS_STATIONS).unwrap_or(false),
            price: money.fuel_price,
        };
        let now = self.moment().now;
        let (judged, account) = self.world(|world| {
            let judged = world.judge_fill(member, (vehicle, level), pumps, now);
            let seat = world.seats.get(&member.id);
            (judged, seat.and_then(|seat| seat.account.clone()))
        });
        let fill = match judged {
            Judged::Ignored => return,
            Judged::Refused(decisions) => return self.dispatch(*decisions),
            Judged::ToPay(fill) => fill,
        };
        let payer = account
            .as_deref()
            .and_then(account_key)
            .filter(|_| money.enabled);
        match payer.zip(fill.payment()) {
            Some((key, change)) => self.money_proposed(Proposal {
                player: member.id.get(),
                account: key.to_owned(),
                change,
                cause: Cause::Purchase,
                event: None,
                fill_up: Some(fill),
            }),
            None => self.fill_up_settled(member.id.get(), &fill, true),
        }
    }

    /// The price of `fill` was taken from `player` (`paid`), or was not.
    pub(super) fn fill_up_settled(&self, player: u64, fill: &FillUp, paid: bool) {
        let (player, now) = (PlayerId::new(player), self.moment().now);
        let decisions = self.world(|world| world.settle_fill(player, fill, paid, now));
        self.dispatch(decisions);
    }

    /// Whether the fill-up `proposal` pays is over already: its vehicle is gone, or it waited too
    /// long. Nothing is paid for it then.
    pub(super) fn fill_up_over(&self, proposal: &Proposal) -> bool {
        proposal
            .fill_up
            .is_some_and(|fill| !self.world(|world| world.fill_waits(&fill)))
    }
}
