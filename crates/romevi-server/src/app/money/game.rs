// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players' games and the server's money: each game is told its player's balances (the order
//! `money`) when its push stream opens and whenever one changes, and what a game reports of its
//! own money (`money.moved`) is put to the resources as changes, then made or refused. A refused
//! change is put back in the game by telling it the server's balances again.
use romevi_session::Order;
use romevi_session::PlayerId;
use romevi_session::order::Money;
use romevi_session::packet::ToServer;

use std::sync::atomic::Ordering;
use std::time::Instant;

use crate::app::{Hub, Requester};
use crate::world::decisions::Decisions;
use crate::world::money::{Balances, Change, Proposal, account_key, dollars, game_changes};

impl Hub {
    /// The order `money` for the player `id`: their balances (their start amounts the first
    /// time); none when they have no portal account, the server keeps no money or the database
    /// fails.
    pub(crate) fn money_order(&self, id: PlayerId) -> Option<Order> {
        let settings = self.money_settings();
        if !settings.enabled {
            return None;
        }
        let account = self.world(|world| world.seats.get(&id)?.account.clone())?;
        let key = account_key(&account)?;
        let balances = self.money().seen(key, settings.start).ok()?;
        let now = Instant::now();
        self.world(|world| {
            let seat = world.seats.get_mut(&id);
            seat.map(|seat| seat.money.write(balances, now))
        });
        Some(money_order(balances))
    }

    /// The server keeps money again (`money_enabled` turned on while players are in): every
    /// game is told its player's balances, once.
    pub(crate) fn follow_money(&self) {
        if !self.money_settings().enabled {
            self.money_was_off.store(true, Ordering::Release);
            return;
        }
        if !self.money_was_off.swap(false, Ordering::AcqRel) {
            return;
        }
        let players: Vec<PlayerId> = self.world(|world| world.seats.keys().copied().collect());
        let mut decisions = Decisions::default();
        for id in players {
            if let Some(told) = self.money_order(id) {
                decisions.order([id], &told);
            }
        }
        self.dispatch(decisions);
    }

    /// Tell the games of every player of `account` (without `account:`) its balances now;
    /// nothing while the server keeps no money.
    pub(crate) fn show_money(&self, account: &str) {
        self.tell_money(account, false);
    }

    /// The same; `holds`: the games made the change themselves and hold these balances already.
    pub(super) fn tell_money(&self, account: &str, holds: bool) {
        if !self.money_settings().enabled {
            return;
        }
        let Ok(Some(balances)) = self.money().balances(account) else {
            return;
        };
        let now = Instant::now();
        let players: Vec<PlayerId> = self.world(|world| {
            world
                .seats
                .iter_mut()
                .filter(|(_, seat)| {
                    seat.left.is_none()
                        && seat.account.as_deref().and_then(account_key) == Some(account)
                })
                .map(|(id, seat)| {
                    if holds {
                        seat.money.agree(balances);
                    } else {
                        seat.money.write(balances, now);
                    }
                    *id
                })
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
            if self.own_money_arrived(asking.id, change) {
                self.tell_money(key, true);
                continue;
            }
            self.money_proposed(Proposal {
                player: asking.id.get(),
                account: key.to_owned(),
                change,
                cause,
                event: None,
                fill_up: None,
            });
        }
    }
}

impl Hub {
    /// `asking`'s game made a new body (`packet` says so): it gives it the server's money again.
    pub(crate) fn money_of_new_body(&self, asking: &Requester, packet: &ToServer) {
        if matches!(packet, ToServer::LookMade { .. }) {
            self.world(|world| {
                let seat = world.seats.get_mut(&asking.id);
                seat.map(|seat| seat.money.again(Instant::now()))
            });
        }
    }

    /// Whether `change`, reported by player `id`'s game, is the server's own money arriving there
    /// ([`crate::world::money::Written`]): said in the log, and not to be booked again.
    fn own_money_arrived(&self, id: PlayerId, change: Change) -> bool {
        let Change::Add(purse, amount) = change else {
            return false;
        };
        let now = Instant::now();
        let arrived = self.world(|world| {
            let seat = world.seats.get_mut(&id);
            seat.is_some_and(|seat| seat.money.arrived(purse, amount, now))
        });
        if arrived {
            info!(
                "money",
                "#{}'s game reported {} ({}) that the server had just given it: not booked again",
                id.get(),
                dollars(amount),
                purse.name()
            );
        }
        arrived
    }
}

fn money_order(balances: Balances) -> Order {
    Order::Money(Money {
        cash: balances.cash,
        bank: balances.bank,
    })
}
