// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Account bans: kept in the profile database, apart from anything a resource keeps for a
//! player, so they outlive restarts.

use anyhow::{Context, bail};
use redb::{ReadOnlyTable, ReadableTable, Table, TableDefinition, WriteTransaction};

use super::accounts::{PROFILES, Store};

/// Banned profile id -> `<administrator id>\t<unix seconds>\t<reason>`, then `\t<until>` (unix
/// seconds) for a ban that ends (administrator 0 is the console). A reason holds no tab, so a
/// record of three fields is a ban for ever, as every ban saved before bans could end. Only
/// whether an id is there and, if it is, the ban's end are ever read.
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

/// A ban as the staff read it.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct Ban {
    /// Unix seconds, when the record says.
    pub(crate) given: Option<u64>,
    pub(crate) reason: String,
    /// Its end; none for one for ever.
    pub(crate) until: Option<u64>,
}

/// Make the bans table (part of opening the store).
pub(super) fn ready(txn: &WriteTransaction) -> anyhow::Result<()> {
    txn.open_table(BANS)?;
    Ok(())
}

impl Store {
    /// Whether the profile `account` is banned here at `now` (unix seconds): a ban that ended
    /// holds nobody.
    pub(crate) fn is_banned(&self, account: u64, now: u64) -> anyhow::Result<bool> {
        let bans = self.bans()?;
        let Some(record) = bans.get(account)? else {
            return Ok(false);
        };
        Ok(ban_end(record.value()).is_none_or(|until| now < until))
    }

    /// The ban on the profile `account` that holds at `now`, for the staff to read.
    pub(crate) fn ban_of(&self, account: u64, now: u64) -> anyhow::Result<Option<Ban>> {
        if !self.is_banned(account, now)? {
            return Ok(None);
        }
        let bans = self.bans()?;
        let Some(record) = bans.get(account)? else {
            return Ok(None);
        };
        let until = ban_end(record.value());
        let mut fields = record.value().split('\t').skip(1);
        Ok(Some(Ban {
            given: fields.next().and_then(|at| at.parse().ok()),
            reason: fields.next().unwrap_or_default().to_owned(),
            until,
        }))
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

    /// Ban the profile `account`, by `administrator` (a profile id, or 0 for the console), at
    /// `now`, until `until` (unix seconds; `None` for ever). The caller checked that the
    /// administrator may.
    pub(crate) fn ban_account(
        &self,
        account: u64,
        administrator: u64,
        reason: &Reason,
        now: u64,
        until: Option<u64>,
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
            let mut record = format!("{administrator}\t{now}\t{}", reason.text());
            if let Some(until) = until {
                record.push_str(&format!("\t{until}"));
            }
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

/// The end of the ban `record` (unix seconds), or `None` for a ban for ever. A damaged record
/// keeps its ban for ever: one with more or fewer fields, a time that does not read as a number,
/// or an end that is not after the ban was given (an end cut short still reads as a number).
fn ban_end(record: &str) -> Option<u64> {
    let mut fields = record.split('\t');
    let (_administrator, given, _reason) = (fields.next()?, fields.next()?, fields.next()?);
    let until: u64 = fields.next()?.parse().ok()?;
    let given: u64 = given.parse().ok()?;
    (fields.next().is_none() && until > given).then_some(until)
}

#[cfg(test)]
mod tests {
    use super::super::accounts::tests::TempFile;
    use super::*;
    use crate::store::names::Rules;

    fn reason() -> Reason {
        Reason::parse("Repeated disruption").unwrap()
    }

    #[test]
    fn a_ban_changes_nothing_else() {
        let store = Store::in_memory();
        let admin = store.sign_in("admin-account", "Admin Person", 1).unwrap();
        let player = store.sign_in("player-account", "Player One", 1).unwrap();
        store
            .ban_account(player.id, admin.id, &reason(), 5, None)
            .unwrap();
        assert!(store.is_banned(player.id, 5).unwrap());
        assert!(!store.is_banned(admin.id, 5).unwrap());
        assert_eq!(store.profile(player.id).unwrap(), Some(player));
    }

    #[test]
    fn no_self_ban_and_no_bad_reasons() {
        let store = Store::in_memory();
        let admin = store.sign_in("admin-account", "Boss", 1).unwrap();
        assert!(
            store
                .ban_account(admin.id, admin.id, &reason(), 5, None)
                .is_err()
        );
        assert!(!store.is_banned(admin.id, 5).unwrap());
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
            store.ban_account(player.id, 0, &reason(), 5, None).unwrap();
            player
        };
        let store = Store::open(&file.0, Rules::default()).unwrap();
        assert!(store.is_banned(player.id, 5).unwrap());
        assert_eq!(store.profile(player.id).unwrap(), Some(player));
    }

    #[test]
    fn an_unban_lifts_a_ban_once_and_only_known_accounts_are_banned() {
        let store = Store::in_memory();
        let player = store.sign_in("player-account", "Player One", 1).unwrap();
        // The console may ban.
        store.ban_account(player.id, 0, &reason(), 5, None).unwrap();
        assert!(store.unban_account(player.id).unwrap());
        assert!(!store.is_banned(player.id, 5).unwrap());
        assert!(!store.unban_account(player.id).unwrap());
        assert!(store.ban_account(12345, 0, &reason(), 5, None).is_err());
        assert!(!store.is_banned(12345, 5).unwrap());
        assert!(
            store
                .ban_account(player.id, 777, &reason(), 5, None)
                .is_err()
        );
        assert!(!store.is_banned(player.id, 5).unwrap());
    }

    #[test]
    fn a_ban_with_an_end_holds_until_then_and_old_records_hold_for_ever() {
        let store = Store::in_memory();
        let player = store.sign_in("player-account", "Player One", 1).unwrap();
        store
            .ban_account(player.id, 0, &reason(), 100, Some(200))
            .unwrap();
        assert!(store.is_banned(player.id, 100).unwrap());
        assert!(store.is_banned(player.id, 199).unwrap());
        assert!(!store.is_banned(player.id, 200).unwrap());
        // A ban given again replaces the first, here with one for ever.
        store
            .ban_account(player.id, 0, &reason(), 300, None)
            .unwrap();
        assert!(store.is_banned(player.id, u64::MAX).unwrap());
        assert_eq!(ban_end("0\t5\tspam"), None);
        assert_eq!(ban_end("0\t5\tspam\t90"), Some(90));
    }

    #[test]
    fn a_damaged_record_keeps_its_ban_for_ever() {
        for record in [
            "",
            "0\t100\tspam\t",
            "0\t100\tspam\tsoon",
            "0\t100\tspam\t-1",
            // Over what 64 bits hold.
            "0\t100\tspam\t99999999999999999999999",
            // Cut short, or not after the ban was given.
            "0\t100\tspam\t20",
            "0\t100\tspam\t0",
            "0\t100\tspam\t100",
            // The time it was given is lost, or there is a field too many.
            "0\tthen\tspam\t200",
            "0\t100\tspam\t200\t300",
        ] {
            assert_eq!(ban_end(record), None, "{record:?}");
        }
    }

    #[test]
    fn a_damaged_or_old_record_in_the_table_still_bans() {
        let store = Store::in_memory();
        for (account, record) in [(1, "0\t5\tspam"), (2, "0\t100\tspam\t20"), (3, "")] {
            store
                .change_bans("a test's record", |bans| {
                    bans.insert(account, record)?;
                    Ok(())
                })
                .unwrap();
            assert!(store.is_banned(account, u64::MAX).unwrap(), "{record:?}");
        }
    }
}
