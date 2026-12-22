// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players' games and the server's money: each game is told its player's balances (the order
//! `money`) when its push stream opens and whenever one changes, and what a game reports of its
//! own money (`money.moved`) is put to the resources as changes, then made or refused. A refused
//! change is put back in the game by telling it the server's balances again.
use romevi_session::Order;
use romevi_session::PlayerId;
use romevi_session::order::Money;

use crate::app::{Hub, Requester};
use crate::world::decisions::Decisions;
use crate::world::money::{Balances, Proposal, account_key, game_changes};

impl Hub {
    /// The order `money` for the player `id`: their balances (their start amounts the first
    /// time); none when they have no portal account or the database fails.
    pub(crate) fn money_order(&self, id: PlayerId) -> Option<Order> {
        let account = self.world(|world| world.seats.get(&id)?.account.clone())?;
        let key = account_key(&account)?;
        let balances = self.money().seen(key, self.money_settings().start).ok()?;
        Some(money_order(balances))
    }

    /// Tell the games of every player of `account` (without `account:`) its balances now.
    pub(crate) fn show_money(&self, account: &str) {
        let Ok(Some(balances)) = self.money().balances(account) else {
            return;
        };
        let players: Vec<PlayerId> = self.world(|world| {
            world
                .seats
                .iter()
                .filter(|(_, seat)| {
                    seat.left.is_none()
                        && seat.account.as_deref().and_then(account_key) == Some(account)
                })
                .map(|(id, _)| *id)
                .collect()
        });
        if players.is_empty() {
            return;
        }
        let mut decisions = Decisions::default();
        decisions.order(players, &money_order(balances));
        self.dispatch(decisions);
    }

    /// `asking`'s game reports its own money moved by `cash` and `bank` dollars: each change it
    /// asks for is put to the resources ([`Hub::money_proposed`]). A player without a portal
    /// account has no money on the server, and their report changes nothing.
    pub(crate) fn game_money(&self, asking: &Requester, cash: i64, bank: i64) {
        let account = self.world(|world| {
            let seat = world.seats.get(&asking.id)?;
            (seat.connection == asking.connection && seat.left.is_none())
                .then(|| seat.account.clone())
                .flatten()
        });
        let Some(key) = account.as_deref().and_then(account_key) else {
            return;
        };
        for (change, cause) in game_changes(cash, bank) {
            self.money_proposed(Proposal {
                player: asking.id.get(),
                account: key.to_owned(),
                change,
                cause,
                event: None,
            });
        }
    }
}

fn money_order(balances: Balances) -> Order {
    Order::Money(Money {
        cash: balances.cash,
        bank: balances.bank,
    })
}
