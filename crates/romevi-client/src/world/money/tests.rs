// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's money kept to the server's, against a wallet of our own.

use std::time::{Duration, Instant};

use romevi_session::order::Money;
use romevi_session::packet::ToServer;

use super::keep::{Held, Keeper, LANDING_WAIT, POLL_EVERY, Wallet};

/// A wallet that holds what it is given, and counts the writes.
#[derive(Default)]
pub(super) struct Fake {
    pub(super) held: Held,
    pub(super) writes: usize,
    pub(super) bank_writes: usize,
    /// The most the wallet takes, as the game caps it; 0 for no cap.
    most: i64,
    /// The most the bank holds, as the game's tiers have room; 0 for no cap.
    bank_most: i64,
    /// The most one bank write takes out, as a take of a few stacks; 0 for no cap.
    take_most: i64,
    /// Whether cash put into an empty wallet shows only once [`Fake::book_cash`] is called, as the
    /// game's own credit does, and the credits handed over.
    pub(super) credits_later: bool,
    pub(super) credits: Vec<i64>,
    /// Whether a bank write shows only once [`Fake::book`] is called, and what it will be then.
    pub(super) books_later: bool,
    unbooked: Option<i64>,
    readable: bool,
}

impl Fake {
    pub(super) fn with(cash: i64, bank: i64) -> Self {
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
        if self.credits_later && self.held.cash == 0 {
            self.credits.push(cash);
            return Some(Held { cash, ..self.held });
        }
        self.held.cash = if self.most > 0 {
            cash.min(self.most)
        } else {
            cash
        };
        Some(self.held)
    }

    fn set_bank(&mut self, bank: i64) -> Option<Held> {
        self.bank_writes += 1;
        let from = self.held.bank;
        let mut after = bank;
        if self.bank_most > 0 {
            after = after.min(self.bank_most.max(from));
        }
        if self.take_most > 0 {
            after = after.max(from - self.take_most);
        }
        if after == from {
            return None;
        }
        if self.books_later {
            self.unbooked = Some(after);
        } else {
            self.held.bank = after;
        }
        Some(Held {
            bank: after,
            ..self.held
        })
    }
}

impl Fake {
    /// The game books every credit it was handed.
    pub(super) fn book_cash(&mut self) {
        self.held.cash += self.credits.drain(..).sum::<i64>();
    }

    /// The game books the bank write it was handed.
    pub(super) fn book(&mut self) {
        if let Some(bank) = self.unbooked.take() {
            self.held.bank = bank;
        }
    }
}

pub(super) fn money(cash: i64, bank: i64) -> Money {
    Money { cash, bank }
}

/// Frames from `start`, one poll apart: what each reported.
pub(super) fn polls(
    keeper: &mut Keeper,
    wallet: &mut Fake,
    start: Instant,
    count: u32,
) -> Vec<ToServer> {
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
fn the_game_s_bank_is_raised_and_lowered_to_the_server_s() {
    let start = Instant::now();
    let mut keeper = Keeper::default();
    let mut wallet = Fake::with(0, 5_000);
    keeper.told(money(0, 1_000));
    assert_eq!(keeper.frame(&mut wallet, true, start), None);
    assert_eq!(
        wallet.held.bank, 1_000,
        "a higher bank in the game is lowered"
    );
    assert!(polls(&mut keeper, &mut wallet, start, 3).is_empty());
    // The game spends from its bank: told, and once the server answers, it is raised again.
    wallet.held.bank -= 400;
    assert_eq!(
        polls(&mut keeper, &mut wallet, start + POLL_EVERY * 3, 2),
        [ToServer::MoneyMoved {
            cash: 0,
            bank: -400
        }]
    );
    keeper.told(money(0, 1_000));
    let later = start + Duration::from_secs(5);
    assert_eq!(keeper.frame(&mut wallet, true, later), None);
    assert_eq!(wallet.held.bank, 1_000);
    assert_eq!(wallet.bank_writes, 2);
    assert!(polls(&mut keeper, &mut wallet, later, 3).is_empty());
}

#[test]
fn a_bank_without_room_keeps_what_it_took_and_tells_nothing() {
    let start = Instant::now();
    let mut keeper = Keeper::default();
    let mut wallet = Fake::with(0, 0);
    wallet.bank_most = 250;
    keeper.told(money(0, 10_000));
    keeper.frame(&mut wallet, true, start);
    assert_eq!(wallet.held.bank, 250);
    assert!(polls(&mut keeper, &mut wallet, start, 4).is_empty());
    assert_eq!(
        wallet.bank_writes, 2,
        "tried once more after it came closer, then left"
    );
    assert!(polls(&mut keeper, &mut wallet, start + POLL_EVERY * 4, 8).is_empty());
    assert_eq!(wallet.bank_writes, 2);
}

#[test]
fn a_bank_write_the_game_books_later_is_not_told_as_the_game_s() {
    let start = Instant::now();
    let mut keeper = Keeper::default();
    let mut wallet = Fake::with(0, 3_000);
    wallet.books_later = true;
    keeper.told(money(0, 1_000));
    keeper.frame(&mut wallet, true, start);
    assert_eq!(wallet.held.bank, 3_000, "not booked yet");
    assert!(polls(&mut keeper, &mut wallet, start, 2).is_empty());
    wallet.book();
    assert!(polls(&mut keeper, &mut wallet, start + POLL_EVERY * 2, 4).is_empty());
    assert_eq!(wallet.held.bank, 1_000);
    assert_eq!(wallet.bank_writes, 1);
}

#[test]
fn a_bank_write_the_game_never_books_is_left_after_the_wait() {
    let start = Instant::now();
    let mut keeper = Keeper::default();
    let mut wallet = Fake::with(0, 3_000);
    wallet.books_later = true;
    keeper.told(money(0, 1_000));
    keeper.frame(&mut wallet, true, start);
    let after_wait = start + LANDING_WAIT;
    assert_eq!(keeper.frame(&mut wallet, true, after_wait), None);
    // Booked after all, past the wait: still the server's own write.
    wallet.book();
    assert!(polls(&mut keeper, &mut wallet, after_wait, 6).is_empty());
    assert_eq!(wallet.held.bank, 1_000);
    assert_eq!(
        wallet.bank_writes, 1,
        "a write that did not move is not tried again"
    );
}

#[test]
fn a_take_of_a_few_stacks_at_a_time_goes_on_until_the_server_s() {
    let start = Instant::now();
    let mut keeper = Keeper::default();
    let mut wallet = Fake::with(0, 10_000);
    wallet.take_most = 4_000;
    keeper.told(money(0, 1_000));
    keeper.frame(&mut wallet, true, start);
    assert_eq!(wallet.held.bank, 6_000);
    assert!(polls(&mut keeper, &mut wallet, start, 4).is_empty());
    assert_eq!(wallet.held.bank, 1_000);
    assert_eq!(wallet.bank_writes, 3);
}
