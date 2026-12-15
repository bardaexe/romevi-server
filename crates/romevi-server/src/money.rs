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
//! - **The console's `money`** ([`command`]) shows and changes a connected player's balances;
//!   players allowed `command.money` may run it too.
use crate::Shared;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[cfg(test)]
mod tests;

/// The most either balance holds: the game's own counter (a signed 32-bit number).
pub(crate) const MAX: i64 = i32::MAX as i64;

/// How many changes wait for the resources at most; older ones are dropped (a server without
/// resources never takes them).
const WAITING: usize = 4096;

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
    reason = "purchases, transfers and spends come from the players' games later"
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

/// What the owner set (`set money_start_cash`, `money_start_bank`, `money_from_game`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Settings {
    /// What an account the server sees for the first time starts with.
    pub start: Balances,
    /// Whether money the game itself hands out counts.
    pub from_game: bool,
}

impl Settings {
    pub(crate) fn from_convars(convars: &BTreeMap<String, String>) -> Self {
        let start = |name: &str| {
            convars
                .get(name)
                .and_then(|value| value.trim().parse::<i64>().ok())
                .filter(|value| (0..=MAX).contains(value))
                .unwrap_or(0)
        };
        Self {
            start: Balances {
                cash: start("money_start_cash"),
                bank: start("money_start_bank"),
            },
            from_game: convars
                .get("money_from_game")
                .and_then(|value| crate::config::switch(value))
                .unwrap_or(true),
        }
    }
}

/// A portal account as the store keys it: without `account:`; none when it is not one (1 to 64
/// letters, digits, `-` and `_`).
pub(crate) fn account_key(account: &str) -> Option<&str> {
    let key = account.strip_prefix("account:").unwrap_or(account);
    let valid = (1..=64).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    valid.then_some(key)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
}

/// The balances, in the server's database.
pub(crate) struct Store {
    db: Mutex<Connection>,
    /// Changes the resources have not heard yet, oldest first.
    changed: Mutex<VecDeque<Changed>>,
}

impl Store {
    /// The table `money` in the database at `path` (made when it is not there).
    pub(crate) fn open(path: &Path) -> anyhow::Result<Self> {
        Self::with(Connection::open(path)?)
    }

    /// A database of its own in memory: a server that was given no world file (tests, the
    /// reference's checks).
    pub(crate) fn memory() -> anyhow::Result<Self> {
        Self::with(Connection::open_in_memory()?)
    }

    fn with(db: Connection) -> anyhow::Result<Self> {
        db.busy_timeout(Duration::from_secs(10))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS money (
                 account TEXT PRIMARY KEY NOT NULL,
                 cash INTEGER NOT NULL CHECK (cash BETWEEN 0 AND 2147483647),
                 bank INTEGER NOT NULL CHECK (bank BETWEEN 0 AND 2147483647),
                 updated INTEGER NOT NULL
             ) STRICT;",
        )?;
        Ok(Self {
            db: Mutex::new(db),
            changed: Mutex::default(),
        })
    }

    fn read(db: &Connection, account: &str) -> rusqlite::Result<Option<Balances>> {
        db.query_row(
            "SELECT cash, bank FROM money WHERE account = ?1",
            [account],
            |row| {
                Ok(Balances {
                    cash: row.get(0)?,
                    bank: row.get(1)?,
                })
            },
        )
        .optional()
    }

    /// The balances of `account` (without `account:`); none when the server never saw it.
    pub(crate) fn balances(&self, account: &str) -> Result<Option<Balances>, Refusal> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        Self::read(&db, account).map_err(storage)
    }

    /// The balances of `account`, which a player has: `start` the first time.
    pub(crate) fn seen(&self, account: &str, start: Balances) -> Result<Balances, Refusal> {
        let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let found = (|| {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let found = match Self::read(&tx, account)? {
                Some(found) => found,
                None => {
                    insert(&tx, account, start)?;
                    start
                }
            };
            tx.commit()?;
            Ok(found)
        })();
        found.map_err(storage)
    }

    /// Change `account`'s balances in one transaction; the old and the new. An account the
    /// server never saw starts at `start`, or, without one, takes only [`Change::Both`] (from
    /// nothing). The resources hear each balance that changed, with `cause`.
    pub(crate) fn change(
        &self,
        account: &str,
        start: Option<Balances>,
        change: Change,
        cause: Cause,
    ) -> Result<(Balances, Balances), Refusal> {
        let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage)?;
        let found = Self::read(&tx, account).map_err(storage)?;
        let old = match (found, start, change) {
            (Some(found), _, _) => found,
            (None, Some(start), _) => start,
            (None, None, Change::Both(_)) => Balances::default(),
            (None, None, _) => return Err(Refusal::Unknown),
        };
        let new = change.apply(old)?;
        let written = if found.is_some() {
            tx.execute(
                "UPDATE money SET cash = ?2, bank = ?3, updated = ?4 WHERE account = ?1",
                params![account, new.cash, new.bank, now()],
            )
            .map(drop)
        } else {
            insert(&tx, account, new)
        };
        written.and_then(|()| tx.commit()).map_err(storage)?;
        drop(db);
        let mut waiting = self.changed.lock().unwrap_or_else(|e| e.into_inner());
        for purse in [Purse::Cash, Purse::Bank] {
            if old.of(purse) != new.of(purse) {
                if waiting.len() >= WAITING {
                    waiting.pop_front();
                }
                waiting.push_back(Changed {
                    account: account.to_owned(),
                    purse,
                    old: old.of(purse),
                    new: new.of(purse),
                    cause,
                });
            }
        }
        Ok((old, new))
    }

    /// The changes the resources have not heard yet, oldest first.
    pub(crate) fn take_changed(&self) -> Vec<Changed> {
        self.changed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect()
    }
}

fn insert(db: &Connection, account: &str, balances: Balances) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO money (account, cash, bank, updated) VALUES (?1, ?2, ?3, ?4)",
        params![account, balances.cash, balances.bank, now()],
    )
    .map(drop)
}

fn storage(error: rusqlite::Error) -> Refusal {
    error!("money", "the money database failed: {error}");
    Refusal::Storage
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
}

impl Shared {
    /// The balances. A server given no world file keeps them in memory.
    pub(crate) fn money(&self) -> &Store {
        self.money.get_or_init(|| {
            Store::memory().unwrap_or_else(|error| panic!("an in-memory database: {error}"))
        })
    }

    pub(crate) fn money_settings(&self) -> Settings {
        self.convars
            .read()
            .map(|convars| Settings::from_convars(&convars))
            .unwrap_or_else(|_| Settings::from_convars(&Default::default()))
    }

    /// A player of `account` joined: an account seen for the first time gets the start amounts.
    pub(crate) fn money_seen(&self, account: &str) {
        let Some(key) = account_key(account) else {
            return;
        };
        let start = self.money_settings().start;
        if let Ok(balances) = self.money().seen(key, start) {
            debug!(
                "money",
                "account {key}: cash {}, bank {}",
                dollars(balances.cash),
                dollars(balances.bank)
            );
        }
    }

    /// A player's game changed its own money: put it to the resources, then make it or refuse
    /// it. Money the game handed out is refused at once when `money_from_game` is off.
    #[allow(
        dead_code,
        reason = "the players' games report their own changes later"
    )]
    pub(crate) fn money_proposed(&self, proposal: Proposal) {
        if proposal.cause == Cause::Gain && !self.money_settings().from_game {
            let _ = self.settle_money(proposal, true);
            return;
        }
        match self.resources.get() {
            Some(service) => {
                if let Err(proposal) = service.money(proposal) {
                    warn!(
                        "money",
                        "the resources' queue is full; a change of money was refused"
                    );
                    let _ = self.settle_money(proposal, true);
                }
            }
            None => {
                let _ = self.settle_money(proposal, false);
            }
        }
    }

    /// The resources answered `proposal` (`refused` when one did): make it, or keep the server's
    /// balances. The old and the new balances, or why not.
    pub(crate) fn settle_money(
        &self,
        proposal: Proposal,
        refused: bool,
    ) -> Result<(Balances, Balances), Refusal> {
        let settings = self.money_settings();
        let made = if refused || (proposal.cause == Cause::Gain && !settings.from_game) {
            Err(Refusal::Refused)
        } else {
            self.money().change(
                &proposal.account,
                Some(settings.start),
                proposal.change,
                proposal.cause,
            )
        };
        if let Err(why) = made {
            debug!(
                "money",
                "#{}'s game changed their money ({}): refused ({}); the server's balances stay",
                proposal.player,
                proposal.cause.name(),
                why.word()
            );
        }
        made
    }
}

/// `$1,234,567`.
pub(crate) fn dollars(amount: i64) -> String {
    let digits = amount.unsigned_abs().to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let sign = if amount < 0 { "-" } else { "" };
    format!("{sign}${grouped}")
}

/// `money <player> [cash|bank set|add|remove <amount>]`, as the console or a player allowed
/// `command.money` typed it (without the name), `by` whom (for the log): what to show, or why
/// not.
pub(crate) fn command(shared: &Shared, args: &[&str], by: &str) -> Result<String, String> {
    const USAGE: &str = "use money <player> or money <player> cash|bank set|add|remove <amount>";
    let player = args
        .first()
        .and_then(|id| id.parse::<u64>().ok())
        .ok_or(USAGE)?;
    let (name, account) = {
        let lobby = shared.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let id = romevi_session::PlayerId::new(player);
        let seat = lobby
            .seats
            .get(&id)
            .filter(|seat| seat.left.is_none())
            .ok_or_else(|| format!("no player {player} is connected"))?;
        (lobby.name(id), seat.account.clone())
    };
    let who = format!("{name} · #{player}");
    let key = account
        .as_deref()
        .and_then(account_key)
        .ok_or_else(|| format!("{who} has no portal account, so no money"))?;
    let start = shared.money_settings().start;
    let store = shared.money();
    match args[1..] {
        [] => {
            let balances = store
                .seen(key, start)
                .map_err(|_| "the money database failed; the log says why".to_owned())?;
            Ok(format!(
                "{who}: cash {} · bank {}",
                dollars(balances.cash),
                dollars(balances.bank)
            ))
        }
        [purse, action, amount] => {
            let purse = Purse::parse(purse).ok_or(USAGE)?;
            let amount = amount
                .parse::<i64>()
                .ok()
                .filter(|n| *n >= 0)
                .ok_or_else(|| format!("the amount is a whole number, 0 to {}", dollars(MAX)))?;
            // Past the limit it is refused as the change it is.
            let amount = amount.min(MAX + 1);
            let change = match action.to_ascii_lowercase().as_str() {
                "set" => Change::Set(purse, amount),
                "add" => Change::Add(purse, amount),
                "remove" => Change::Remove(purse, amount),
                _ => return Err(USAGE.to_owned()),
            };
            let what = purse.name();
            match store.change(key, Some(start), change, Cause::Console) {
                Ok((old, new)) => {
                    info!(
                        "money",
                        "{who}: {what} {} → {} by {by}",
                        dollars(old.of(purse)),
                        dollars(new.of(purse))
                    );
                    Ok(format!(
                        "{who}: {what} {} (was {})",
                        dollars(new.of(purse)),
                        dollars(old.of(purse))
                    ))
                }
                Err(Refusal::NotEnough) => Err(format!(
                    "{who} has only {} {what}; nothing was taken",
                    dollars(
                        store
                            .balances(key)
                            .ok()
                            .flatten()
                            .unwrap_or_default()
                            .of(purse)
                    )
                )),
                Err(Refusal::Limit) => Err(format!(
                    "a balance holds at most {}; nothing changed",
                    dollars(MAX)
                )),
                Err(_) => Err("the money database failed; the log says why".to_owned()),
            }
        }
        _ => Err(USAGE.to_owned()),
    }
}
