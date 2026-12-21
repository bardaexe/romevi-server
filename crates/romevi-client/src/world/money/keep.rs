// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own money kept to the server's, and its own changes told: pure, with the game
//! behind [`Wallet`].
//!
//! - **What the game shows.** The server's cash and bank ([`Keeper::told`]) are written into the
//!   game when they arrive and whenever watching starts again (the player in the world, landed
//!   and alive), so a spawn or a rejoin shows the server's money.
//! - **The bank lands later.** The game books a bank write on its own time, a moment after it.
//!   Until the game's bank shows what the write said it will ([`Wallet::set_bank`]), or for
//!   [`LANDING_WAIT`] at most, nothing is told; then what the bank holds is taken as known. A
//!   bank that came closer to the server's but not all the way (the game's room, or a take of
//!   only a few stacks at once) is written again; one that did not move is left.
//! - **What the game did.** While watching, the game's money is read every [`POLL_EVERY`]. A
//!   change from what the game last held is told once it has settled (read the same twice), so
//!   cash and bank booked in two steps (an ATM) are told as one move. The server answers each
//!   report with its balances, made or refused, which are written in turn.
//! - Nothing is told before the server sent its balances (a player without a portal account has
//!   none), nor what changed while not watching: that is overwritten by the server's cash when
//!   watching starts again.

use std::time::{Duration, Instant};

use romevi_session::order::Money;
use romevi_session::packet::ToServer;

/// How often the game's money is read while watching.
pub(super) const POLL_EVERY: Duration = Duration::from_millis(250);

/// The longest a bank write is waited for to show in the game's money, which books it a moment
/// later. How long the game takes needs checking in the game.
pub(super) const LANDING_WAIT: Duration = Duration::from_secs(3);

/// What the game's wallet and bank hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Held {
    pub cash: i64,
    pub bank: i64,
}

/// The game's money.
pub(super) trait Wallet {
    /// What it holds now; none when it cannot be read.
    fn read(&mut self) -> Option<Held>;
    /// Set the wallet's cash to `cash`: what it holds then, or none when it was not set.
    fn set_cash(&mut self, cash: i64) -> Option<Held>;
    /// Set the bank to `bank`: what it will hold once the game has booked it (short of `bank`
    /// when the game took only a part), or none when nothing was handed to the game.
    fn set_bank(&mut self, bank: i64) -> Option<Held>;
}

#[derive(Debug, Default)]
pub(super) struct Keeper {
    /// The server's balances as it last told them, and whether they are still to be written.
    server: Option<Money>,
    fresh: bool,
    /// What the game held when it was last written, read at the start of watching, or told.
    known: Option<Held>,
    /// What the game held at the last read.
    seen: Option<Held>,
    /// When the next read is due.
    next_read: Option<Instant>,
    /// A bank write the game has not shown yet.
    landing: Option<Landing>,
}

/// A bank write waiting to show in the game's money.
#[derive(Clone, Copy, Debug)]
struct Landing {
    /// What the game's bank will hold once it has booked the write.
    expected: i64,
    /// The game's bank before the write.
    from: i64,
    /// When it is no longer waited for.
    until: Instant,
}

impl Keeper {
    /// The server's balances arrived.
    pub(super) fn told(&mut self, money: Money) {
        self.server = Some(money);
        self.fresh = true;
    }

    /// One frame: the game's money read when due, the server's written, and the game's own
    /// change to tell, if one settled. `watching`: the player is in the world, landed and alive.
    pub(super) fn frame(
        &mut self,
        wallet: &mut impl Wallet,
        watching: bool,
        now: Instant,
    ) -> Option<ToServer> {
        let Some(server) = self.server.filter(|_| watching) else {
            self.known = None;
            self.seen = None;
            self.landing = None;
            return None;
        };
        let due =
            self.fresh || self.known.is_none() || self.next_read.is_none_or(|next| now >= next);
        if !due {
            return None;
        }
        self.next_read = Some(now + POLL_EVERY);
        let held = wallet.read()?;
        if let Some(landing) = self.landing {
            if held.bank != landing.expected && now < landing.until {
                return None;
            }
            self.landed(landing, held, server);
        }
        let Some(known) = self.known else {
            self.write(wallet, server, held, now);
            return None;
        };
        if self.seen != Some(held) {
            self.seen = Some(held);
            return None;
        }
        if held != known {
            self.known = Some(held);
            // The server answers this with its balances: what it said before is out of date.
            self.fresh = false;
            return Some(ToServer::MoneyMoved {
                cash: held.cash - known.cash,
                bank: held.bank - known.bank,
            });
        }
        if self.fresh {
            self.write(wallet, server, held, now);
        }
        None
    }

    /// A bank write shown, or waited for long enough: what the game's bank holds is known (its
    /// cash is told as ever), and the bank written again when the write brought it closer to the
    /// server's but not all the way.
    fn landed(&mut self, landing: Landing, held: Held, server: Money) {
        self.landing = None;
        let known = self.known.unwrap_or(held);
        self.known = Some(Held {
            bank: held.bank,
            ..known
        });
        self.seen = Some(held);
        let closer = held.bank.abs_diff(server.bank) < landing.from.abs_diff(server.bank);
        if closer && held.bank != server.bank {
            self.fresh = true;
        }
    }

    /// The server's cash and bank into the game's when it holds other: what the game holds then
    /// is what is known, and a bank write waits to land.
    fn write(&mut self, wallet: &mut impl Wallet, server: Money, held: Held, now: Instant) {
        let after = if held.cash == server.cash {
            Some(held)
        } else {
            wallet.set_cash(server.cash)
        };
        let after = after.or_else(|| wallet.read()).unwrap_or(held);
        if after.bank != server.bank
            && let Some(expected) = wallet.set_bank(server.bank)
        {
            self.landing = Some(Landing {
                expected: expected.bank,
                from: after.bank,
                until: now + LANDING_WAIT,
            });
        }
        self.known = Some(after);
        self.seen = Some(after);
        self.fresh = false;
    }
}
