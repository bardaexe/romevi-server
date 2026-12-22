// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A fill-up at one of the game's gas stations (`world::rules::vehicles::fill_up`), paid. The
//! price goes the way every change the game makes to its own money goes: put to the resources
//! (`Player.OnMoneyChanging`, cause `purchase`), then taken or refused. The tank follows the
//! money: refused, it goes back to what it held; taken, the resources hear of it
//! (`Vehicle.OnFilledUp`).
//!
//! It is free when the server keeps no money or the player has no account here: their balance is
//! then not the server's to take from.
use romevi_session::PlayerId;

use crate::app::{Hub, Requester};
use crate::world::money::{Cause, FillUp, Proposal, account_key};

/// The place type whose switch lets the game's gas stations fill a tank.
const GAS_STATIONS: &str = "gas_stations";

impl Hub {
    /// `member`'s game reports `fill`.
    pub(crate) fn filled_up(&self, member: &Requester, fill: FillUp) {
        let open = self
            .features_for(member.id)
            .switch(GAS_STATIONS)
            .unwrap_or(false);
        let (allowed, account) = self.world(|world| {
            let account = world
                .seats
                .get(&member.id)
                .and_then(|seat| seat.account.clone());
            (world.may_fill(member, &fill), account)
        });
        let key = account.as_deref().and_then(account_key);
        if !allowed || !open {
            self.dispatch(fill.taken_back(member.id));
            // What the game took for it is given back: the server's balances were not touched.
            if let Some(key) = key {
                self.show_money(key);
            }
            return;
        }
        let paid = key
            .filter(|_| self.money_settings().enabled)
            .zip(fill.payment());
        match paid {
            Some((key, change)) => self.money_proposed(Proposal {
                player: member.id.get(),
                account: key.to_owned(),
                change,
                cause: Cause::Purchase,
                fill_up: Some(fill),
            }),
            None => self.dispatch(fill.told(member.id)),
        }
    }

    /// The price of `fill` was taken from `player` (`paid`), or was not.
    pub(super) fn fill_up_settled(&self, player: u64, fill: &FillUp, paid: bool) {
        let player = PlayerId::new(player);
        self.dispatch(if paid {
            fill.told(player)
        } else {
            fill.taken_back(player)
        });
    }
}
