// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 7e580b64:
// `mods/sixm/src/wallet.rs` (`MOST`, `first_stack` and its test, `get`, `add`), which follows
// VISE's `VISE::_ADD_CASH` (https://github.com/letilav0/VISE, core/src/cash.cpp, MIT). Changed
// by the ROME VI contributors, 2026: split into the modules below; the wallet is set to a total
// (the server's) rather than changed by an amount, and every read gives the wallet and the bank
// together; the checks are made once and logged; the stash is not read. The bank's raise is
// ported from the same file at commit 439c426f (see `bank.rs`), its read over every stack and
// its lowering from FasterMP's later commit 48e6c2d6 (see `stacks.rs` and `take.rs`).

//! The player's own money in the game: the wallet (cash) and the bank, read and set.
//!
//! - [`read`]: what the wallet and the bank hold: the wallet as the game sums it, the bank over
//!   every one of its stacks, as the game's HUD, ATMs and bank app show it.
//! - [`set_cash`]: the wallet set to a total. Its first stack takes the change; a wallet with no
//!   cash item yet gets one from the game's own credit. Then the HUD, the map and the wheel are
//!   told, as the game tells them after a booking.
//! - [`set_bank`]: the bank set to a total the game's own ways: raised through its bank
//!   transaction, as far as the game's tiers have room, and lowered through its remove
//!   transaction on the bank's stacks, a few stacks a write. Its stacks are never written by
//!   hand: that makes the game refuse the bank's own transactions afterwards. The game books
//!   either a moment later, so the answer is what the bank will hold then.
//!
//! Every function is called only when its first bytes are this build's ([`available`],
//! [`bank_available`], [`bank_take_available`]), under the game's native lock. Read from the
//! title with a disassembler for build 1.0.2.1; whether the HUD, the ATMs and the shops show
//! what [`set_cash`] and [`set_bank`] wrote needs checking in the game.

mod bank;
mod calls;
pub mod sites;
mod stacks;
mod take;

use std::sync::OnceLock;

use crate::image::Image;
use crate::ui::code;

pub use sites::MOST;

/// What the player's wallet and bank hold, in dollars, each from 0 to [`MOST`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub cash: i64,
    pub bank: i64,
}

/// Why the money was not read or the wallet not set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("the game's money code is not what this build has")]
    Unavailable,
    #[error("the player has no inventory yet")]
    NoInventory,
    #[error("the wallet's cash is split in stacks and its first stack cannot give that much")]
    Split,
    #[error("the wallet's cash item did not take the new amount")]
    NotTaken,
    #[error("the wallet has no cash item, so nothing can be taken from it")]
    NoCash,
    #[error("the wallet is not ready for the game's credit")]
    NotReady,
    #[error("the game refused the credit")]
    Refused,
    #[error("the game's bank has no stack that holds money to take from")]
    BankEmpty,
    #[error("the game refused to take the money out of its bank")]
    TakeRefused,
    #[error("the game's bank has no room for more: its room grows with the game's story")]
    BankNoRoom,
    #[error("the game faulted in its money code")]
    Faulted,
}

/// Which groups of the title's money functions are this build's: checked once, and logged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Support {
    read: bool,
    write: bool,
    credit: bool,
    bank: bool,
    bank_take: bool,
    hud: bool,
}

fn support(image: &Image) -> Support {
    static SUPPORT: OnceLock<Support> = OnceLock::new();
    *SUPPORT.get_or_init(|| {
        // The bank is read over its stacks with the item walk of `sites::WRITE`.
        let read = code::all_hold(image, &sites::READ) && code::all_hold(image, &sites::WRITE);
        let write = read;
        let credit = code::holds(image, &sites::PAY_CREDIT);
        let bank = write && credit && code::all_hold(image, &sites::BANK);
        Support {
            read,
            write,
            credit,
            bank,
            bank_take: bank && code::all_hold(image, &sites::BANK_TAKE),
            hud: code::all_hold(image, &sites::HUD),
        }
    })
}

/// Whether the wallet and the bank can be read, and the wallet set, in this build.
pub fn available(image: &Image) -> bool {
    let support = support(image);
    support.read && support.write
}

/// Whether the bank can be raised in this build.
pub fn bank_available(image: &Image) -> bool {
    support(image).bank
}

/// Whether the bank can also be lowered in this build.
pub fn bank_take_available(image: &Image) -> bool {
    support(image).bank_take
}

/// What the wallet and the bank hold now.
///
/// # Safety
/// On the game's main thread, from the frame tick.
pub unsafe fn read(image: &Image) -> Result<Held, Error> {
    if !support(image).read {
        return Err(Error::Unavailable);
    }
    // SAFETY: the caller's promise; the functions were checked just now.
    unsafe { calls::read(image) }
}

/// Set the wallet to `cash` (within 0 to [`MOST`]): what the wallet and the bank hold then.
///
/// # Safety
/// On the game's main thread, from the frame tick.
pub unsafe fn set_cash(image: &Image, cash: i64) -> Result<Held, Error> {
    let support = support(image);
    if !(support.read && support.write) {
        return Err(Error::Unavailable);
    }
    let may = calls::May {
        credit: support.credit,
        take: false,
        hud: support.hud,
    };
    // SAFETY: the caller's promise; the functions were checked just now.
    unsafe { calls::set_cash(image, cash, may) }
}

/// Set the bank to `bank` (within 0 to [`MOST`]) through the game's own transactions: what the
/// wallet and the bank will hold once the game has booked it (a moment later). A raise may come
/// short when the game's tiers had less room, a take when the first stacks hold less (the next
/// write takes more). [`Error::Unavailable`] for a take when [`bank_take_available`] is false.
///
/// # Safety
/// On the game's main thread, from the frame tick.
pub unsafe fn set_bank(image: &Image, bank: i64) -> Result<Held, Error> {
    let support = support(image);
    if !support.bank {
        return Err(Error::Unavailable);
    }
    let may = calls::May {
        credit: false,
        take: support.bank_take,
        hud: support.hud,
    };
    // SAFETY: the caller's promise; the functions were checked just now.
    unsafe { calls::set_bank(image, bank, may) }
}

/// The first stack's new quantity so that the wallet (`before` in all, `first` in its first
/// stack) ends at `after`; none when the first stack alone cannot take the whole change (a take
/// larger than it holds), so nothing is written rather than a part of it.
pub fn first_stack(before: i64, first: i64, after: i64) -> Option<i64> {
    let others = before.checked_sub(first)?;
    let new_first = after.checked_sub(others)?;
    (0..=MOST).contains(&new_first).then_some(new_first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_take_is_whole_or_nothing() {
        // One stack: any take within it.
        assert_eq!(first_stack(100, 100, 30), Some(30));
        assert_eq!(first_stack(100, 100, 0), Some(0));
        // Two stacks (60 + 40): the first can give at most its 60.
        assert_eq!(first_stack(100, 60, 40), Some(0));
        assert_eq!(first_stack(100, 60, 30), None);
        // Adding always fits in the first stack, up to the limit.
        assert_eq!(first_stack(100, 60, 150), Some(110));
        assert_eq!(first_stack(MOST, MOST, MOST), Some(MOST));
        assert_eq!(first_stack(MOST, 1, MOST), Some(1));
    }
}
