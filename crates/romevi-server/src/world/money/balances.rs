// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! An account's two balances, the changes asked of them, and why one is refused.
use super::MAX;

/// One of an account's two balances.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purse {
    Cash,
    Bank,
}

impl Purse {
    /// Its name in the API and on the console: `cash` or `bank`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Cash => "cash",
            Self::Bank => "bank",
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "cash" => Some(Self::Cash),
            "bank" => Some(Self::Bank),
            _ => None,
        }
    }
}

/// Why a balance changed (`Player.OnMoneyChanged`'s `cause`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "the players' games do not tell a purchase from another spend yet"
)]
pub(crate) enum Cause {
    /// A resource changed it.
    Script,
    /// A purchase in the game, as the server accepted it.
    Purchase,
    /// Cash to bank or back, at an ATM or in the app.
    Transfer,
    /// Money the game itself handed out: loot, a sale, a robbery.
    Gain,
    /// Money the game took with no purchase open: a fee, a bet, a dance.
    Spend,
    /// The console's `money` (or a player allowed `command.money`).
    Console,
}

impl Cause {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Script => "script",
            Self::Purchase => "purchase",
            Self::Transfer => "transfer",
            Self::Gain => "gain",
            Self::Spend => "spend",
            Self::Console => "console",
        }
    }
}

/// An account's two balances.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Balances {
    pub cash: i64,
    pub bank: i64,
}

impl Balances {
    pub(crate) fn of(self, purse: Purse) -> i64 {
        match purse {
            Purse::Cash => self.cash,
            Purse::Bank => self.bank,
        }
    }

    fn with(mut self, purse: Purse, amount: i64) -> Self {
        match purse {
            Purse::Cash => self.cash = amount,
            Purse::Bank => self.bank = amount,
        }
        self
    }

    fn valid(self) -> bool {
        (0..=MAX).contains(&self.cash) && (0..=MAX).contains(&self.bank)
    }
}

/// What a change asks for. Amounts are whole and 0 or more; anything above [`MAX`] is refused
/// as the change it is (`limit`, or `not-enough` when it takes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Set(Purse, i64),
    Add(Purse, i64),
    Remove(Purse, i64),
    /// Cash to the bank.
    Deposit(i64),
    /// The bank to cash.
    Withdraw(i64),
    /// A price taken from both balances, all of it or nothing.
    Pay(Balances),
    /// Both balances at once (`Player.SetMoney`).
    Both(Balances),
}

/// Why a change was not made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// A negative amount.
    Invalid,
    /// A balance would pass [`MAX`].
    Limit,
    /// They have less than it takes.
    NotEnough,
    /// The server never saw this account (a change that needs one).
    Unknown,
    /// A resource's `Player.OnMoneyChanging` refused it, or `money_from_game` is off.
    Refused,
    /// The database failed (said in the log).
    Storage,
    /// The server keeps no money (`set money_enabled off`).
    Unsupported,
}

impl Refusal {
    /// The word scripts get (`false, 'not-enough'`).
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::Limit => "limit",
            Self::NotEnough => "not-enough",
            Self::Unknown => "gone",
            Self::Refused => "refused",
            Self::Storage => "storage",
            Self::Unsupported => "unsupported",
        }
    }
}

impl Change {
    /// What `old` becomes, or why it cannot.
    pub(crate) fn apply(self, old: Balances) -> Result<Balances, Refusal> {
        let amount = |n: i64| if n < 0 { Err(Refusal::Invalid) } else { Ok(n) };
        let new = match self {
            Self::Set(purse, n) => old.with(purse, amount(n)?),
            Self::Add(purse, n) => old.with(purse, old.of(purse).saturating_add(amount(n)?)),
            Self::Remove(purse, n) => {
                let n = amount(n)?;
                if n > old.of(purse) {
                    return Err(Refusal::NotEnough);
                }
                old.with(purse, old.of(purse) - n)
            }
            Self::Deposit(n) | Self::Withdraw(n) => {
                let n = amount(n)?;
                let (from, to) = match self {
                    Self::Deposit(_) => (Purse::Cash, Purse::Bank),
                    _ => (Purse::Bank, Purse::Cash),
                };
                if n > old.of(from) {
                    return Err(Refusal::NotEnough);
                }
                old.with(from, old.of(from) - n)
                    .with(to, old.of(to).saturating_add(n))
            }
            Self::Pay(price) => {
                let (cash, bank) = (amount(price.cash)?, amount(price.bank)?);
                if cash > old.cash || bank > old.bank {
                    return Err(Refusal::NotEnough);
                }
                Balances {
                    cash: old.cash - cash,
                    bank: old.bank - bank,
                }
            }
            Self::Both(new) => {
                amount(new.cash)?;
                amount(new.bank)?;
                new
            }
        };
        if new.valid() {
            Ok(new)
        } else {
            Err(Refusal::Limit)
        }
    }
}

/// A balance that changed, as the resources hear it (`Player.OnMoneyChanged`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Changed {
    /// The portal account, without `account:`.
    pub account: String,
    pub purse: Purse,
    pub old: i64,
    pub new: i64,
    pub cause: Cause,
}
