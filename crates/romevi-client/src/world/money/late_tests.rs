// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's money booked by the game a moment later, or much later, is never told as money of
//! the game's own.

use std::time::{Duration, Instant};

use romevi_session::packet::ToServer;

use super::keep::{Held, Keeper, LANDING_WAIT, POLL_EVERY};
use super::late::LATE_FOR;
use super::tests::{Fake, money, polls};

const CASH: i64 = 5_000;
const BANK: i64 = 800;

/// A player who joins with an empty wallet, which the game fills a moment later.
fn joined(start: Instant) -> (Keeper, Fake) {
    let mut keeper = Keeper::default();
    let mut wallet = Fake::with(0, 0);
    wallet.credits_later = true;
    keeper.told(money(CASH, BANK));
    assert_eq!(keeper.frame(&mut wallet, true, start), None);
    assert_eq!(wallet.credits, [CASH]);
    (keeper, wallet)
}

fn has_the_server_s(wallet: &Fake) {
    let server = Held {
        cash: CASH,
        bank: BANK,
    };
    assert_eq!(wallet.held, server);
}

/// The game hands out `cash` more: told, and only that.
fn a_find_is_told(keeper: &mut Keeper, wallet: &mut Fake, cash: i64, start: Instant) {
    wallet.held.cash += cash;
    assert_eq!(
        polls(keeper, wallet, start, 4),
        [ToServer::MoneyMoved { cash, bank: 0 }]
    );
}

#[test]
fn cash_for_an_empty_wallet_is_not_told_when_it_arrives() {
    let start = Instant::now();
    let (mut keeper, mut wallet) = joined(start);
    assert!(polls(&mut keeper, &mut wallet, start, 2).is_empty());
    wallet.book_cash();
    let booked = start + POLL_EVERY * 2;
    assert!(polls(&mut keeper, &mut wallet, booked, 6).is_empty());
    has_the_server_s(&wallet);
    assert_eq!(wallet.writes, 1, "handed over once");
    a_find_is_told(&mut keeper, &mut wallet, 120, booked + POLL_EVERY * 6);
}

#[test]
fn a_spawn_or_a_new_body_with_an_empty_wallet_tells_nothing_either() {
    let mut start = Instant::now();
    let (mut keeper, mut wallet) = joined(start);
    wallet.book_cash();
    for _ in 0..3 {
        start += Duration::from_secs(60);
        assert!(polls(&mut keeper, &mut wallet, start, 4).is_empty());
        let away = start + POLL_EVERY * 5;
        assert_eq!(keeper.frame(&mut wallet, false, away), None);
        wallet.held.cash = 0;
        assert!(polls(&mut keeper, &mut wallet, away, 2).is_empty());
        wallet.book_cash();
        assert!(polls(&mut keeper, &mut wallet, away + POLL_EVERY * 2, 6).is_empty());
        has_the_server_s(&wallet);
    }
}

#[test]
fn cash_booked_long_after_the_wait_is_still_the_server_s() {
    let start = Instant::now();
    let (mut keeper, mut wallet) = joined(start);
    let late = start + LANDING_WAIT * 3;
    assert!(polls(&mut keeper, &mut wallet, start + LANDING_WAIT, 4).is_empty());
    assert_eq!(wallet.held.bank, BANK, "the bank does not wait for ever");
    wallet.book_cash();
    assert!(polls(&mut keeper, &mut wallet, late, 6).is_empty());
    has_the_server_s(&wallet);
    assert_eq!(wallet.writes, 1);
    a_find_is_told(&mut keeper, &mut wallet, 50, late + POLL_EVERY * 6);
}

#[test]
fn a_death_before_the_cash_is_booked_doubles_nothing() {
    let start = Instant::now();
    let (mut keeper, mut wallet) = joined(start);
    let dead = start + POLL_EVERY;
    assert_eq!(keeper.frame(&mut wallet, false, dead), None);
    let back = dead + Duration::from_secs(8);
    assert!(polls(&mut keeper, &mut wallet, back, 3).is_empty());
    wallet.book_cash();
    assert!(polls(&mut keeper, &mut wallet, back + POLL_EVERY * 3, 6).is_empty());
    has_the_server_s(&wallet);
}

#[test]
fn cash_that_never_comes_is_handed_over_again() {
    let start = Instant::now();
    let (mut keeper, mut wallet) = joined(start);
    wallet.credits.clear();
    assert!(polls(&mut keeper, &mut wallet, start + LANDING_WAIT, 4).is_empty());
    assert_eq!(wallet.writes, 1);
    let later = start + LANDING_WAIT * 2 + LATE_FOR;
    assert!(polls(&mut keeper, &mut wallet, later, 3).is_empty());
    assert_eq!(wallet.credits, [CASH]);
    wallet.book_cash();
    assert!(polls(&mut keeper, &mut wallet, later + POLL_EVERY * 3, 4).is_empty());
    has_the_server_s(&wallet);
}

#[test]
fn a_transfer_while_money_is_late_is_told_and_a_late_bank_is_not() {
    let start = Instant::now();
    let mut keeper = Keeper::default();
    let mut wallet = Fake::with(CASH, 0);
    wallet.books_later = true;
    keeper.told(money(CASH, BANK));
    keeper.frame(&mut wallet, true, start);
    let after = start + LANDING_WAIT;
    assert_eq!(keeper.frame(&mut wallet, true, after), None);
    wallet.held.cash -= 300;
    wallet.held.bank += 300;
    assert_eq!(
        polls(&mut keeper, &mut wallet, after, 3),
        [ToServer::MoneyMoved {
            cash: -300,
            bank: 300
        }]
    );
    keeper.told(money(CASH - 300, BANK + 300));
    wallet.held.bank += BANK;
    let booked = after + POLL_EVERY * 3;
    assert!(polls(&mut keeper, &mut wallet, booked, 6).is_empty());
    assert_eq!(wallet.held.bank, BANK + 300);
}
