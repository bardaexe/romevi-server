// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's money on its way into a player's game. The game may book it a moment later, and
//! mods up to 1.0.1 then report the server's own money as a change of the game's: once it is
//! recognised here, it is not booked a second time.

use std::time::{Duration, Instant};

use super::{Balances, Purse};

/// How long after the server's money was written into a game its arrival may be reported: the
/// game's booking and the mod's wait for a new body, with room for a slow PC.
pub(crate) const WRITTEN_FOR: Duration = Duration::from_secs(10);

/// The most the mod puts into the game's wallet and its bank.
const GAME_MOST: i64 = 999_999_999;

/// What a player's game was told of their money, and what of it may still arrive there.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Written {
    told: Balances,
    arriving: Option<Arriving>,
}

/// One write that may still be reported, each part once.
#[derive(Clone, Copy, Debug)]
struct Arriving {
    cash: i64,
    bank: i64,
    /// What the bank was raised by.
    raised: i64,
    until: Instant,
}

impl Written {
    /// The game was told `balances` at `now`, and writes them.
    pub(crate) fn write(&mut self, balances: Balances, now: Instant) {
        let raised = shown(balances.bank) - shown(self.told.bank);
        self.told = balances;
        self.arrive(raised, now);
    }

    /// The game was told `balances`, which it holds already: it made the change itself.
    pub(crate) fn agree(&mut self, balances: Balances) {
        self.told = balances;
    }

    /// The game writes the same balances again at `now`: the player spawned, or got a new body.
    pub(crate) fn again(&mut self, now: Instant) {
        self.arrive(0, now);
    }

    fn arrive(&mut self, raised: i64, now: Instant) {
        self.arriving = Some(Arriving {
            cash: shown(self.told.cash),
            bank: shown(self.told.bank),
            raised,
            until: now + WRITTEN_FOR,
        });
    }

    /// Whether `amount` more in `purse`, reported at `now`, is the server's own money arriving:
    /// exactly what was written, shortly after. Each write counts once.
    pub(crate) fn arrived(&mut self, purse: Purse, amount: i64, now: Instant) -> bool {
        let Some(arriving) = self
            .arriving
            .as_mut()
            .filter(|arriving| amount > 0 && now < arriving.until)
        else {
            return false;
        };
        match purse {
            Purse::Cash if amount == arriving.cash => arriving.cash = 0,
            Purse::Bank if amount == arriving.bank || amount == arriving.raised => {
                arriving.bank = 0;
                arriving.raised = 0;
            }
            _ => return false,
        }
        true
    }
}

/// What the game shows of `balance`.
fn shown(balance: i64) -> i64 {
    balance.min(GAME_MOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HAS: Balances = Balances {
        cash: 5_000,
        bank: 800,
    };

    #[test]
    fn exactly_what_was_written_arrives_once_and_shortly_after() {
        let start = Instant::now();
        let mut written = Written::default();
        assert!(!written.arrived(Purse::Cash, 5_000, start), "nothing told");
        written.write(HAS, start);
        assert!(!written.arrived(Purse::Cash, 4_999, start));
        assert!(!written.arrived(Purse::Bank, 5_000, start));
        assert!(written.arrived(Purse::Cash, 5_000, start));
        assert!(!written.arrived(Purse::Cash, 5_000, start), "only once");
        assert!(written.arrived(Purse::Bank, 800, start));
        written.write(HAS, start);
        let late = start + WRITTEN_FOR;
        assert!(!written.arrived(Purse::Cash, 5_000, late));
        // A spawn or a new body: the same balances are written again.
        written.again(late);
        assert!(written.arrived(Purse::Cash, 5_000, late));
    }

    #[test]
    fn a_raise_of_the_bank_arrives_and_the_game_s_own_change_is_no_write() {
        let start = Instant::now();
        let mut written = Written::default();
        written.write(HAS, start);
        let raised = Balances { bank: 1_000, ..HAS };
        written.write(raised, start);
        assert!(written.arrived(Purse::Bank, 200, start));
        assert!(!written.arrived(Purse::Bank, 1_000, start), "one raise");
        // Two equal finds one after the other are two finds.
        let mut written = Written::default();
        written.write(Balances::default(), start);
        assert!(!written.arrived(Purse::Cash, 50, start));
        written.agree(Balances { cash: 50, bank: 0 });
        assert!(!written.arrived(Purse::Cash, 50, start));
    }

    #[test]
    fn more_than_the_game_shows_arrives_as_the_most_it_shows() {
        let start = Instant::now();
        let mut written = Written::default();
        let rich = Balances {
            cash: GAME_MOST + 7,
            bank: 0,
        };
        written.write(rich, start);
        assert!(written.arrived(Purse::Cash, GAME_MOST, start));
    }
}
