// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a player's game reports of its own money (`money.moved`: how far its cash and its bank
//! went up or down), read as the changes the server is asked to make.
//!
//! - The cash down and the bank up by the same amount is a deposit, the other way round a
//!   withdrawal: one [`Cause::Transfer`] that moves both balances, or neither.
//! - Otherwise each balance that moved is a change of its own: up is money the game handed out
//!   ([`Cause::Gain`]), down money it took ([`Cause::Spend`]).
//!
//! The game cannot tell a purchase from any other spend, so none is read as [`Cause::Purchase`]:
//! that is a price the server set itself (`fill_up`). An amount past what a balance holds
//! is asked as it is, and refused by the
//! balances' own rules (`limit`, `not-enough`).
use super::{Cause, Change, Purse};

/// The changes `cash` and `bank` (dollars up, or down when negative) ask for, in the order they
/// are put to the resources.
pub(crate) fn game_changes(cash: i64, bank: i64) -> Vec<(Change, Cause)> {
    if cash < 0 && bank > 0 && cash.unsigned_abs() == bank.unsigned_abs() {
        return vec![(Change::Deposit(bank), Cause::Transfer)];
    }
    if cash > 0 && bank < 0 && cash.unsigned_abs() == bank.unsigned_abs() {
        return vec![(Change::Withdraw(cash), Cause::Transfer)];
    }
    [(Purse::Cash, cash), (Purse::Bank, bank)]
        .into_iter()
        .filter_map(|(purse, moved)| one(purse, moved))
        .collect()
}

/// One balance moved by `moved` dollars: none when it did not move.
fn one(purse: Purse, moved: i64) -> Option<(Change, Cause)> {
    let amount = i64::try_from(moved.unsigned_abs()).unwrap_or(i64::MAX);
    match moved.signum() {
        1 => Some((Change::Add(purse, amount), Cause::Gain)),
        -1 => Some((Change::Remove(purse, amount), Cause::Spend)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cash_into_the_bank_is_one_deposit_and_back_one_withdrawal() {
        assert_eq!(
            game_changes(-500, 500),
            vec![(Change::Deposit(500), Cause::Transfer)]
        );
        assert_eq!(
            game_changes(250, -250),
            vec![(Change::Withdraw(250), Cause::Transfer)]
        );
    }

    #[test]
    fn money_up_is_a_gain_and_down_a_spend() {
        assert_eq!(
            game_changes(120, 0),
            vec![(Change::Add(Purse::Cash, 120), Cause::Gain)]
        );
        assert_eq!(
            game_changes(0, -80),
            vec![(Change::Remove(Purse::Bank, 80), Cause::Spend)]
        );
    }

    #[test]
    fn balances_that_move_by_different_amounts_are_two_changes() {
        assert_eq!(
            game_changes(-50, 30),
            vec![
                (Change::Remove(Purse::Cash, 50), Cause::Spend),
                (Change::Add(Purse::Bank, 30), Cause::Gain),
            ]
        );
        assert_eq!(
            game_changes(40, 10),
            vec![
                (Change::Add(Purse::Cash, 40), Cause::Gain),
                (Change::Add(Purse::Bank, 10), Cause::Gain),
            ]
        );
    }

    #[test]
    fn nothing_moved_asks_nothing_and_the_extremes_stay_whole() {
        assert!(game_changes(0, 0).is_empty());
        assert_eq!(
            game_changes(i64::MIN, 0),
            vec![(Change::Remove(Purse::Cash, i64::MAX), Cause::Spend)]
        );
        assert_eq!(
            game_changes(i64::MAX, i64::MIN),
            vec![
                (Change::Add(Purse::Cash, i64::MAX), Cause::Gain),
                (Change::Remove(Purse::Bank, i64::MAX), Cause::Spend),
            ]
        );
    }
}
