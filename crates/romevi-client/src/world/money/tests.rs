// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's money kept to the server's, against a wallet of our own.

use std::time::{Duration, Instant};

use romevi_session::order::Money;
use romevi_session::packet::ToServer;

use super::keep::{Held, Keeper, POLL_EVERY, Wallet};

/// A wallet that holds what it is given, and counts the writes.
#[derive(Default)]
struct Fake {
    held: Held,
    writes: usize,
    bank_writes: usize,
    /// The most the wallet takes, as the game caps it; 0 for no cap.
    most: i64,
    /// The most the bank takes in, as the game's tiers have room; 0 for no cap.
    bank_room: i64,
    readable: bool,
}

impl Fake {
    fn with(cash: i64, bank: i64) -> Self {
        Self {
            held: Held { cash, bank },
            readable: true,
            ..Self::default()
        }
    }
}

impl Wallet for Fake {
    fn read(&mut self) -> Option<Held> {
        self.readable.then_some(self.held)
    }

    fn set_cash(&mut self, cash: i64) -> Option<Held> {
        self.writes += 1;
        self.held.cash = if self.most > 0 {
            cash.min(self.most)
        } else {
            cash
        };
        Some(self.held)
    }

    fn set_bank(&mut self, bank: i64) -> Option<Held> {
        self.bank_writes += 1;
        assert!(bank > self.held.bank, "the bank is only ever raised");
        let wanted = bank - self.held.bank;
        let taken = if self.bank_room > 0 {
            wanted.min(self.bank_room)
        } else {
            wanted
        };
        self.held.bank += taken;
        Some(self.held)
    }
}

fn money(cash: i64, bank: i64) -> Money {
    Money { cash, bank }
}

/// Frames from `start`, one poll apart: what each reported.
fn polls(keeper: &mut Keeper, wallet: &mut Fake, start: Instant, count: u32) -> Vec<ToServer> {
    (1..=count)
        .filter_map(|step| keeper.frame(wallet, true, start + POLL_EVERY * step))
        .collect()
}

#[test]
fn the_server_s_cash_goes_in_the_game_and_its_own_changes_are_told_once_settled() {
    let start = Instant::now();
    let mut keeper = Keeper::default();
    let mut wallet = Fake::with(40, 900);
    // Nothing before the server's balances.
    assert_eq!(keeper.frame(&mut wallet, true, start), None);
    assert_eq!(wallet.writes, 0);
    keeper.told(money(1_500, 20_000));
    assert_eq!(keeper.frame(&mut wallet, true, start), None);
    assert_eq!(
        wallet.held,
        Held {
            cash: 1_500,
            bank: 20_000
        },
        "the cash is set and the bank raised"
    );
    // The game takes 200 cash: told once it reads the same twice.
    wallet.held.cash -= 200;
    assert_eq!(
        polls(&mut keeper, &mut wallet, start, 3),
        [ToServer::MoneyMoved {
            cash: -200,
            bank: 0
        }]
    );
    // Cash and bank booked a frame apart are one move.
    let later = start + Duration::from_secs(10);
    wallet.held.cash -= 300;
    assert_eq!(keeper.frame(&mut wallet, true, later), None);
    wallet.held.bank += 300;
    assert_eq!(
        polls(&mut keeper, &mut wallet, later, 3),
        [ToServer::MoneyMoved {
            cash: -300,
            bank: 300
        }]
    );
    assert_eq!(wallet.writes, 1);
}

#[test]
fn the_server_s_answer_is_written_and_never_told_back() {
    let start = Instant::now();
    let mut keeper = Keeper::default();
    let mut wallet = Fake::with(0, 0);
    keeper.told(money(100, 0));
    keeper.frame(&mut wallet, true, start);
    wallet.held.cash = 600;
    assert_eq!(polls(&mut keeper, &mut wallet, start, 2).len(), 1);
    // Refused: the server's 100 goes back in the game, and that is no change of the game's.
    keeper.told(money(100, 0));
    let later = start + Duration::from_secs(5);
    assert_eq!(keeper.frame(&mut wallet, true, later), None);
    assert_eq!(wallet.held.cash, 100);
    assert!(polls(&mut keeper, &mut wallet, later, 4).is_empty());
}

#[test]
fn a_change_while_not_watching_is_overwritten_when_watching_starts_again() {
    let start = Instant::now();
    let mut keeper = Keeper::default();
    let mut wallet = Fake::with(0, 50);
    keeper.told(money(700, 0));
    keeper.frame(&mut wallet, true, start);
    // Dead: the game's own fee is neither told nor kept.
    wallet.held.cash = 400;
    assert_eq!(keeper.frame(&mut wallet, false, start + POLL_EVERY), None);
    assert_eq!(
        keeper.frame(&mut wallet, true, start + POLL_EVERY * 2),
        None
    );
    assert_eq!(wallet.held.cash, 700);
    assert!(polls(&mut keeper, &mut wallet, start + POLL_EVERY * 2, 3).is_empty());
}

#[test]
fn the_game_s_cap_and_an_unreadable_wallet_tell_nothing() {
    let start = Instant::now();
    let mut keeper = Keeper::default();
    let mut wallet = Fake::with(0, 0);
    wallet.most = 999;
    keeper.told(money(5_000, 0));
    keeper.frame(&mut wallet, true, start);
    assert_eq!(wallet.held.cash, 999);
    assert!(polls(&mut keeper, &mut wallet, start, 4).is_empty());
    assert_eq!(wallet.writes, 1, "written once, not every frame");
    wallet.readable = false;
    wallet.held.cash = 10;
    assert!(polls(&mut keeper, &mut wallet, start + POLL_EVERY * 4, 4).is_empty());
}

#[test]
fn reads_wait_for_their_time() {
    let start = Instant::now();
    let mut keeper = Keeper::default();
    let mut wallet = Fake::with(0, 0);
    keeper.told(money(10, 0));
    keeper.frame(&mut wallet, true, start);
    wallet.held.cash = 25;
    // Within the same poll the change is not even seen.
    assert_eq!(
        keeper.frame(&mut wallet, true, start + POLL_EVERY / 2),
        None
    );
    assert_eq!(keeper.frame(&mut wallet, true, start + POLL_EVERY), None);
    assert_eq!(
        keeper.frame(&mut wallet, true, start + POLL_EVERY * 2),
        Some(ToServer::MoneyMoved { cash: 15, bank: 0 })
    );
}

#[test]
fn the_game_s_bank_is_raised_but_never_lowered() {
    let start = Instant::now();
    let mut keeper = Keeper::default();
    let mut wallet = Fake::with(0, 5_000);
    keeper.told(money(0, 1_000));
    assert_eq!(keeper.frame(&mut wallet, true, start), None);
    assert_eq!(wallet.held.bank, 5_000, "a higher bank in the game is kept");
    assert_eq!(wallet.bank_writes, 0);
    assert!(polls(&mut keeper, &mut wallet, start, 3).is_empty());
    // The game spends from its bank: told, and once the server answers, nothing is raised.
    wallet.held.bank -= 4_500;
    assert_eq!(
        polls(&mut keeper, &mut wallet, start + POLL_EVERY * 3, 2),
        [ToServer::MoneyMoved {
            cash: 0,
            bank: -4_500
        }]
    );
    keeper.told(money(0, 1_000));
    let later = start + Duration::from_secs(5);
    assert_eq!(keeper.frame(&mut wallet, true, later), None);
    assert_eq!(
        wallet.held.bank, 1_000,
        "a lower bank is raised to the server's"
    );
    assert_eq!(wallet.bank_writes, 1);
    assert!(polls(&mut keeper, &mut wallet, later, 3).is_empty());
}

#[test]
fn a_bank_without_room_keeps_what_it_took_and_tells_nothing() {
    let start = Instant::now();
    let mut keeper = Keeper::default();
    let mut wallet = Fake::with(0, 0);
    wallet.bank_room = 250;
    keeper.told(money(0, 10_000));
    keeper.frame(&mut wallet, true, start);
    assert_eq!(wallet.held.bank, 250);
    assert!(polls(&mut keeper, &mut wallet, start, 4).is_empty());
    assert_eq!(wallet.bank_writes, 1, "raised once, not every frame");
}
