// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Account bans belong to the host's account database, independently of characters.
use super::{PROFILES, Store};
use anyhow::{Context, ensure};
use redb::{ReadableTable, TableDefinition};

const BANS: TableDefinition<u64, &str> = TableDefinition::new("moderation_bans");

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reason(String);
impl Reason {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        (!text.is_empty() && text.len() <= 256 && !text.chars().any(char::is_control))
            .then(|| Self(text.to_owned()))
    }
    pub(crate) fn text(&self) -> &str {
        &self.0
    }
}

pub(super) fn ready(write: &redb::WriteTransaction) -> anyhow::Result<()> {
    write.open_table(BANS)?;
    Ok(())
}

impl Store {
    pub(crate) fn is_banned(&self, account: u64) -> anyhow::Result<bool> {
        let read = self.db.begin_read()?;
        let bans = read.open_table(BANS)?;
        Ok(bans.get(account)?.is_some())
    }

    /// Permission is checked against the authenticated administrator before this call.
    pub(crate) fn ban_account(
        &self,
        account: u64,
        administrator: u64,
        reason: &Reason,
        now: u64,
    ) -> anyhow::Result<()> {
        ensure!(
            account != administrator,
            "cannot ban your own administrator account"
        );
        let write = self.db.begin_write()?;
        {
            let profiles = write.open_table(PROFILES)?;
            ensure!(profiles.get(account)?.is_some(), "account does not exist");
            ensure!(
                administrator == 0 || profiles.get(administrator)?.is_some(),
                "administrator account does not exist"
            );
            let record = format!("{administrator}\t{now}\t{}", reason.text());
            write.open_table(BANS)?.insert(account, record.as_str())?;
        }
        write.commit().context("saving account ban")
    }

    pub(crate) fn unban_account(&self, account: u64) -> anyhow::Result<bool> {
        let write = self.db.begin_write()?;
        let removed = write.open_table(BANS)?.remove(account)?.is_some();
        write.commit().context("removing account ban")?;
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_ban_does_not_change_other_accounts_or_character_profiles() {
        // Given two registered accounts with their normal profiles.
        let store = Store::in_memory();
        let admin = store.sign_in("owner-account", "owner_one", 1).unwrap();
        let player = store.sign_in("player-account", "player_one", 1).unwrap();
        let reason = Reason::parse("Repeated disruption").unwrap();
        // When the administrator bans the player.
        store.ban_account(player.id, admin.id, &reason, 2).unwrap();
        // Then only that account is refused, and its saved identity remains intact.
        assert!(store.is_banned(player.id).unwrap());
        assert!(!store.is_banned(admin.id).unwrap());
        assert_eq!(store.profile(player.id).unwrap(), Some(player));
    }

    #[test]
    fn self_ban_and_invalid_reasons_cannot_lock_out_an_administrator() {
        // Given an existing administrator account.
        let store = Store::in_memory();
        let admin = store.sign_in("owner-account", "owner_one", 1).unwrap();
        // When a command attempts to ban the same account.
        let result = store.ban_account(admin.id, admin.id, &Reason::parse("mistake").unwrap(), 2);
        // Then no ban is committed, and multiline or oversized reasons are rejected.
        assert!(result.is_err());
        assert!(!store.is_banned(admin.id).unwrap());
        assert!(Reason::parse("first\nsecond").is_none());
        assert!(Reason::parse(&"x".repeat(257)).is_none());
    }

    #[test]
    fn committed_account_bans_survive_database_reopen() {
        // Given a dedicated temporary on-disk account database.
        let mut random = [0; 8];
        getrandom::fill(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!(
            "romevi-ban-test-{}.redb",
            u64::from_le_bytes(random)
        ));
        let store = Store::open(&path, crate::names::Rules::default()).unwrap();
        let admin = store.sign_in("owner-account", "owner_one", 1).unwrap();
        let player = store.sign_in("player-account", "player_one", 1).unwrap();
        store
            .ban_account(
                player.id,
                admin.id,
                &Reason::parse("Persistent test ban").unwrap(),
                2,
            )
            .unwrap();
        drop(store);
        // When the server reopens its database.
        let reopened = Store::open(&path, crate::names::Rules::default()).unwrap();
        // Then the ban is still enforced without altering the player's profile.
        assert!(reopened.is_banned(player.id).unwrap());
        assert_eq!(reopened.profile(player.id).unwrap(), Some(player));
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }
}
