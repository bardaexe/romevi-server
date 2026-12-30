// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Money: the cash and the bank balance of every portal account on this server, kept by the
//! server in its own database (`db/world.sqlite`, table `money`) and changed only here.
//!
//! - **Balances** are whole numbers from 0 to [`MAX`] (2,147,483,647, the game's own counter),
//!   per portal account and per server (not per routing bucket). A change that would pass the
//!   limit is refused with `limit` and nothing changes; there is no silent clamp, and the table's
//!   `CHECK` refuses such a row as well.
//! - **Every change is one transaction**: a deposit or a withdrawal moves both balances or
//!   neither, also with two connections to the same file.
//! - **First sight**: an account the server sees for the first time (a player joins, or a script
//!   asks for a connected player's money) starts with `money_start_cash` and
//!   `money_start_bank`; once only.
//! - **Hooks**: each change is kept for the resources, which hear it as `Player.OnMoneyChanged`
//!   (`resources::host`). A change a player's game made by itself (a [`Proposal`]: an ATM, a fee,
//!   loot) is first put to `Player.OnMoneyChanging`, which may refuse it.
//! - **Off** (`set money_enabled off`): nothing is given, changed or heard, the balances stay in
//!   the database as they are, and the game's money HUD is off (the hub lays it over
//!   `world::features`).
//! - **The console's `money`** (`app::money::command`) shows and changes a connected player's balances;
//!   players allowed `command.money` may run it too.
//! - **The game's own money**: each player's game shows the server's balances (the order
//!   `money`) and reports what it did with money by itself (`money.moved`), read as changes by
//!   `from_game` and put to the resources as [`Proposal`]s.
//!
//! Here: the balances and their changes (`balances`), the game's reports read as changes
//! (`from_game`), what a fill-up at a gas station costs (`fill_up`), the owner's
//! settings (`settings`), the server's money on its way into a game (`written`), and how accounts and amounts are written;
//! the store in the server's database and the console's `money` are the hub's side,
//! `app/money/`.
mod balances;
mod fill_up;
mod from_game;
mod settings;
mod written;

pub(crate) use balances::{Balances, Cause, Change, Changed, Purse, Refusal};
pub(crate) use fill_up::{FillUp, cost};
pub(crate) use from_game::game_changes;
pub(crate) use settings::{FROM_GAME, FromGame, SETTINGS, Settings};
pub(crate) use written::Written;

/// The most either balance holds: the game's own counter (a signed 32-bit number).
pub(crate) const MAX: i64 = i32::MAX as i64;

/// The longest portal account id, in bytes.
const MAX_ACCOUNT: usize = 64;
/// The digits between the commas of an amount.
const GROUP_DIGITS: usize = 3;

/// A portal account as the store keys it: without `account:`; none when it is not one (1 to 64
/// letters, digits, `-` and `_`).
pub(crate) fn account_key(account: &str) -> Option<&str> {
    let key = account.strip_prefix("account:").unwrap_or(account);
    let valid = (1..=MAX_ACCOUNT).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    valid.then_some(key)
}

/// A change a player's game made to its own money (an ATM, a fee, loot), as the server is
/// asked to take it: put to the resources (`Player.OnMoneyChanging`), then made or refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Proposal {
    pub player: u64,
    /// Their portal account, without `account:`.
    pub account: String,
    pub change: Change,
    pub cause: Cause,
    /// The street event the cash is from.
    pub event: Option<Gained>,
    /// The fill-up this is the price of: the tank follows what becomes of it.
    pub fill_up: Option<FillUp>,
}

/// Cash from one of the game's street events (`crate::world::events`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Gained {
    /// The event's id.
    pub event: u32,
    /// What the player gained from it before, in dollars.
    pub total: i64,
}

/// What the resources said of a [`Proposal`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Answer {
    /// One refused it.
    pub refused: bool,
    /// One agreed to it: its handler returned `true`.
    pub agreed: bool,
}

impl Answer {
    /// Nobody was asked, or nobody minded.
    pub(crate) const SILENT: Self = Self {
        refused: false,
        agreed: false,
    };
    /// Refused.
    pub(crate) const REFUSED: Self = Self {
        refused: true,
        agreed: false,
    };
}

/// `$1,234,567`.
pub(crate) fn dollars(amount: i64) -> String {
    let digits = amount.unsigned_abs().to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / GROUP_DIGITS);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(GROUP_DIGITS) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let sign = if amount < 0 { "-" } else { "" };
    format!("{sign}${grouped}")
}
