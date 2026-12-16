// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Account bans: kept in the profile database, apart from anything a resource keeps for a
//! player, so they outlive restarts.

use anyhow::{Context, bail};
use redb::{ReadOnlyTable, ReadableTable, Table, TableDefinition, WriteTransaction};

use super::accounts::{PROFILES, Store};

/// Banned profile id -> `<administrator id>\t<unix seconds>\t<reason>` (administrator 0 is the
/// console). Only whether an id is there is ever read.
const BANS: TableDefinition<u64, &str> = TableDefinition::new("moderation_bans");

/// The longest reason, in bytes.
const MAX_REASON: usize = 256;

/// A kick or ban reason that was checked: trimmed, 1 to 256 bytes, no control character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reason(String);

impl Reason {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let kept = text.trim();
        match kept.len() {
            0 => None,
            bytes if bytes > MAX_REASON => None,
            _ if kept.contains(char::is_control) => None,
            _ => Some(Self(kept.into())),
        }
    }

    pub(crate) fn text(&self) -> &str {
        &self.0
    }
}

/// Make the bans table (part of opening the store).
pub(super) fn ready(txn: &WriteTransaction) -> anyhow::Result<()> {
    txn.open_table(BANS)?;
    Ok(())
}

impl Store {
    /// Whether the profile `account` is banned here.
    pub(crate) fn is_banned(&self, account: u64) -> anyhow::Result<bool> {
        let record = self.bans()?.get(account)?;
        Ok(record.is_some())
    }

    /// The bans as they stand now.
    fn bans(&self) -> anyhow::Result<ReadOnlyTable<u64, &'static str>> {
        Ok(self.db.begin_read()?.open_table(BANS)?)
    }

    /// Change the bans in one transaction, committed (with `context` on failure) before this
    /// returns.
    fn change_bans<T>(
        &self,
        context: &'static str,
        change: impl FnOnce(&mut Table<'_, u64, &'static str>) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let txn = self.db.begin_write()?;
        let outcome = change(&mut txn.open_table(BANS)?)?;
        txn.commit().context(context)?;
        Ok(outcome)
    }

    /// Ban the profile `account`, by `administrator` (a profile id, or 0 for the console). The
    /// caller checked that the administrator may.
    pub(crate) fn ban_account(
        &self,
        account: u64,
        administrator: u64,
        reason: &Reason,
        now: u64,
    ) -> anyhow::Result<()> {
        if account == administrator {
            bail!("cannot ban your own administrator account");
        }
        let txn = self.db.begin_write()?;
        {
            let profiles = txn.open_table(PROFILES)?;
            if profiles.get(account)?.is_none() {
                bail!("account does not exist");
            }
            if administrator != 0 && profiles.get(administrator)?.is_none() {
                bail!("administrator account does not exist");
            }
            let record = format!("{administrator}\t{now}\t{}", reason.text());
            txn.open_table(BANS)?.insert(account, record.as_str())?;
        }
        txn.commit().context("saving account ban")?;
        Ok(())
    }

    /// Lift the ban on `account`: whether there was one.
    pub(crate) fn unban_account(&self, account: u64) -> anyhow::Result<bool> {
        self.change_bans("removing account ban", |bans| {
            let lifted = bans.remove(account)?;
            Ok(lifted.is_some())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::accounts::tests::TempFile;
    use super::*;
    use crate::identity::names::Rules;

    fn reason() -> Reason {
        Reason::parse("Repeated disruption").unwrap()
    }

    #[test]
    fn a_ban_changes_nothing_else() {
        let store = Store::in_memory();
        let admin = store.sign_in("admin-account", "Admin Person", 1).unwrap();
        let player = store.sign_in("player-account", "Player One", 1).unwrap();
        store
            .ban_account(player.id, admin.id, &reason(), 5)
            .unwrap();
        assert!(store.is_banned(player.id).unwrap());
        assert!(!store.is_banned(admin.id).unwrap());
        assert_eq!(store.profile(player.id).unwrap(), Some(player));
    }

    #[test]
    fn no_self_ban_and_no_bad_reasons() {
        let store = Store::in_memory();
        let admin = store.sign_in("admin-account", "Boss", 1).unwrap();
        assert!(store.ban_account(admin.id, admin.id, &reason(), 5).is_err());
        assert!(!store.is_banned(admin.id).unwrap());
        assert_eq!(Reason::parse("first\nsecond"), None);
        assert_eq!(Reason::parse(&"a".repeat(257)), None);
        assert_eq!(Reason::parse("   "), None);
        assert_eq!(Reason::parse(&"a".repeat(256)).unwrap().text().len(), 256);
        assert_eq!(Reason::parse("  spam  ").unwrap().text(), "spam");
    }

    #[test]
    fn bans_survive_reopening() {
        let file = TempFile::new("bans");
        let player = {
            let store = Store::open(&file.0, Rules::default()).unwrap();
            let player = store.sign_in("player-account", "Player One", 1).unwrap();
            store.ban_account(player.id, 0, &reason(), 5).unwrap();
            player
        };
        let store = Store::open(&file.0, Rules::default()).unwrap();
        assert!(store.is_banned(player.id).unwrap());
        assert_eq!(store.profile(player.id).unwrap(), Some(player));
    }

    #[test]
    fn an_unban_lifts_a_ban_once_and_only_known_accounts_are_banned() {
        let store = Store::in_memory();
        let player = store.sign_in("player-account", "Player One", 1).unwrap();
        // The console may ban.
        store.ban_account(player.id, 0, &reason(), 5).unwrap();
        assert!(store.unban_account(player.id).unwrap());
        assert!(!store.is_banned(player.id).unwrap());
        assert!(!store.unban_account(player.id).unwrap());
        assert!(store.ban_account(12345, 0, &reason(), 5).is_err());
        assert!(!store.is_banned(12345).unwrap());
        assert!(store.ban_account(player.id, 777, &reason(), 5).is_err());
        assert!(!store.is_banned(player.id).unwrap());
    }
}
