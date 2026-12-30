// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's players and its own keys, in one `redb` file (`db/profiles.redb` by default).
//!
//! One profile per portal account, made on its first sign-in. The file also keeps the keys that
//! must outlive a restart: the ticket key (server tickets), the sign-in key (`AUTH`), the
//! server's QUIC identity, and the portal's published keys; and the names the portal said of each
//! account, for a sign-in while it cannot be reached. Only one process may have the file
//! open at a time.
//!
//! Every method is one transaction: a change is seen by all once the method returns, and changes
//! from several threads are put in order by the database's write lock. The file follows behind
//! (`super::profile_file`): no method waits for the disk.

use std::path::Path;

use anyhow::{Context, anyhow, bail};
use redb::{Database, ReadableTable, TableDefinition, WriteTransaction};

use crate::store::names::{NameError, Rules, key, numbered};

use super::bans;
use super::profile_file::{Bytes, FileWriter, InFront};

/// Profile id -> profile record.
pub(super) const PROFILES: TableDefinition<u64, &str> = TableDefinition::new("profiles");
/// Name key (the name in lower case) -> profile id.
const NAMES: TableDefinition<&str, u64> = TableDefinition::new("names");
/// Older servers' Story co-op progress: removed when the file opens.
const CREWS: TableDefinition<&str, &str> = TableDefinition::new("crews");
/// Account id -> its names, as the portal last said them (in the sign-in's own words).
const PORTAL_NAMES: TableDefinition<&str, &str> = TableDefinition::new("portal_names");
/// The server's keys, by name.
const META: TableDefinition<&str, &[u8]> = TableDefinition::new("meta");
const TICKET_KEY: &str = "ticket_key";
const AUTH_SECRET: &str = "auth_secret";
const TRANSPORT_SECRET: &str = "transport_secret";
const PORTAL_KEYS: &str = "portal_keys";
/// The tab-separated fields of a stored profile line.
const RECORD_FIELDS: usize = 5;
/// The bit every profile id made from a portal account has.
const PROFILE_BIT: u64 = 1 << 63;

/// The length of each of the server's own secrets, in bytes (256 bits).
pub const SECRET_LEN: usize = 32;

/// The longest portal account id taken, in bytes.
const MAX_ACCOUNT: usize = 64;
/// The most characters of text kept in one record field.
const MAX_FIELD: usize = 128;

/// A player known to this server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// [`profile_id`] of the account.
    pub id: u64,
    /// The in-game name, unique here without regard to case.
    pub name: String,
    /// The portal account id.
    pub account: String,
    /// Unix seconds of the first sign-in.
    pub first_seen: u64,
    /// Unix seconds of the latest sign-in.
    pub last_seen: u64,
}

impl Profile {
    /// The stored line: name, a legacy field (always `-`), first seen, last seen, account.
    fn record(&self) -> String {
        format!(
            "{}\t-\t{}\t{}\t{}",
            self.name,
            self.first_seen,
            self.last_seen,
            plain(&self.account)
        )
    }

    /// A stored line read back. The second field once held a Story character; it is ignored.
    fn parse(id: u64, record: &str) -> anyhow::Result<Self> {
        let fields: Vec<&str> = record.splitn(RECORD_FIELDS, '\t').collect();
        let [name, _legacy, first_seen, last_seen, account] = fields[..] else {
            bail!("profile {id}: damaged record");
        };
        let seconds = |text: &str| {
            text.parse::<u64>()
                .with_context(|| format!("profile {id}: damaged record"))
        };
        Ok(Self {
            id,
            name: name.to_owned(),
            account: account.to_owned(),
            first_seen: seconds(first_seen)?,
            last_seen: seconds(last_seen)?,
        })
    }
}

/// The profile database and the name rules in force.
pub struct Store {
    pub(super) db: Database,
    /// None for a store that lives in memory only. After `db`: a database that closes gives its
    /// last steps to the writer, which then writes them.
    file: Option<FileWriter>,
    /// The file's bytes, for a backup; none for a store that lives in memory only.
    bytes: Option<Bytes>,
    rules: Rules,
}

/// The memory the database itself keeps read pages and unwritten ones in: small, its file is in
/// memory already.
pub(super) const CACHE_BYTES: usize = 4 * 1024 * 1024;

/// The bytes of the store at `path` when no server has it open, which is an error; none when
/// there is no such file.
pub(crate) fn read_closed(path: &Path) -> anyhow::Result<Option<Vec<u8>>> {
    use redb::StorageBackend;
    if !path.is_file() {
        return Ok(None);
    }
    let opening = || format!("{} is in use: stop the server first", path.display());
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)?;
    let file = redb::backends::FileBackend::new(file).with_context(opening)?;
    let length = usize::try_from(file.len()?)?;
    Ok(Some(file.read(0, length)?))
}

impl Store {
    /// The database at `path`, made if it is not there.
    pub fn open(path: &Path, rules: Rules) -> anyhow::Result<Self> {
        let opening = || format!("opening {}", path.display());
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .with_context(opening)?;
        let file = redb::backends::FileBackend::new(file).with_context(opening)?;
        let name = path.file_name().unwrap_or(path.as_os_str());
        Self::on(file, name.to_string_lossy().into_owned(), rules).with_context(opening)
    }

    /// The database kept in `file`, which the console calls `name`.
    fn on(file: impl redb::StorageBackend, name: String, rules: Rules) -> anyhow::Result<Self> {
        let (front, writer) = InFront::of(file, name)?;
        let bytes = Some(front.bytes());
        let db = Database::builder()
            .set_cache_size(CACHE_BYTES)
            .create_with_backend(front)?;
        let store = Self {
            db,
            file: Some(writer),
            bytes,
            rules,
        };
        store.ready()?;
        Ok(store)
    }

    /// The last save, when the server stops (`super::writer::Writer::finish`).
    pub(crate) fn finish(&self) {
        if let Some(file) = &self.file {
            file.finish();
        }
    }

    /// The store's file as it is now, whole enough to be opened; none for a store that lives in
    /// memory only.
    pub fn snapshot(&self) -> Option<Vec<u8>> {
        let bytes = self.bytes.as_ref()?;
        Some(bytes.read().unwrap_or_else(|e| e.into_inner()).clone())
    }

    /// The store on a test's disk.
    #[cfg(test)]
    pub(crate) fn on_disk(disk: &super::profile_file::TestDisk) -> Self {
        Self::on(
            disk.clone(),
            "a test's profiles".to_owned(),
            Rules::default(),
        )
        .expect("a store on a test's disk")
    }

    /// Waits until everything so far is on the disk.
    #[cfg(test)]
    pub(crate) fn flush(&self) {
        assert!(self.file.as_ref().is_none_or(|file| file.flush()));
    }

    /// A fresh store that lives in memory only.
    #[cfg(test)]
    pub(crate) fn in_memory() -> Self {
        let db = Database::builder()
            .create_with_backend(redb::backends::InMemoryBackend::new())
            .expect("an in-memory database");
        let store = Self {
            db,
            file: None,
            bytes: None,
            rules: Rules::default(),
        };
        store.ready().expect("an in-memory database set up");
        store
    }

    /// Make the tables, drop the retired one, and make any key not made yet. A key that is
    /// there is never replaced: tickets, the sign-in key and the server key stay valid.
    fn ready(&self) -> anyhow::Result<()> {
        let txn = self.db.begin_write()?;
        txn.open_table(PROFILES)?;
        txn.open_table(NAMES)?;
        txn.open_table(PORTAL_NAMES)?;
        bans::ready(&txn)?;
        {
            let mut meta = txn.open_table(META)?;
            for name in [TICKET_KEY, AUTH_SECRET, TRANSPORT_SECRET] {
                if meta.get(name)?.is_none() {
                    meta.insert(name, random_secret()?.as_slice())?;
                }
            }
        }
        txn.delete_table(CREWS)?;
        txn.commit()?;
        Ok(())
    }

    /// The name rules given at open.
    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    /// The secret server tickets are made and checked with (`identity::ticket::Key`).
    pub fn ticket_secret(&self) -> anyhow::Result<[u8; SECRET_LEN]> {
        let bytes = self.meta(TICKET_KEY)?.context("no ticket key")?;
        bytes.try_into().map_err(|_| anyhow!("ticket key length"))
    }

    /// The X25519 secret of the sign-in key (`AUTH`).
    pub fn auth_secret(&self) -> anyhow::Result<[u8; SECRET_LEN]> {
        let bytes = self.meta(AUTH_SECRET)?.context("no sign-in key")?;
        bytes.try_into().map_err(|_| anyhow!("sign-in key length"))
    }

    /// The seed of the server's QUIC identity: its fingerprint is the server key, the same at
    /// every start.
    pub fn transport_secret(&self) -> anyhow::Result<[u8; SECRET_LEN]> {
        let bytes = self.meta(TRANSPORT_SECRET)?.context("no server key")?;
        bytes.try_into().map_err(|_| anyhow!("server key length"))
    }

    /// The portal's keys as `identity/auth/portal.rs` kept them, if it did.
    pub fn portal_keys(&self) -> anyhow::Result<Option<Vec<u8>>> {
        self.meta(PORTAL_KEYS)
    }

    /// Keep the portal's keys for a start without the portal.
    pub fn save_portal_keys(&self, json: &[u8]) -> anyhow::Result<()> {
        let txn = self.db.begin_write()?;
        txn.open_table(META)?.insert(PORTAL_KEYS, json)?;
        txn.commit()?;
        Ok(())
    }

    fn meta(&self, name: &str) -> anyhow::Result<Option<Vec<u8>>> {
        let txn = self.db.begin_read()?;
        let meta = txn.open_table(META)?;
        Ok(meta.get(name)?.map(|value| value.value().to_vec()))
    }

    /// A player the portal vouched for signs in: their profile, made on the first sign-in with
    /// a free name from their display name. A returning player keeps their name.
    pub fn sign_in(&self, account: &str, display_name: &str, now: u64) -> anyhow::Result<Profile> {
        if account.is_empty()
            || account.len() > MAX_ACCOUNT
            || account.chars().any(char::is_control)
        {
            bail!("not a portal account id");
        }
        let id = profile_id(account);
        let txn = self.db.begin_write()?;
        let profile = {
            let mut profiles = txn.open_table(PROFILES)?;
            let known = profiles.get(id)?.map(|record| record.value().to_owned());
            let profile = match known {
                Some(record) => Profile {
                    last_seen: now,
                    ..Profile::parse(id, &record)?
                },
                None => Profile {
                    id,
                    name: self.free_name(&txn, display_name, id)?,
                    account: plain(account),
                    first_seen: now,
                    last_seen: now,
                },
            };
            if profile.account != account {
                // Dropping the transaction unwritten leaves everything as it was.
                bail!("profile {id} belongs to another account");
            }
            profiles.insert(id, profile.record().as_str())?;
            profile
        };
        txn.commit()?;
        Ok(profile)
    }

    /// Player `account` signs in without names, while the portal cannot be reached: their profile, if they
    /// have one here.
    pub(crate) fn sign_in_again(&self, account: &str, now: u64) -> anyhow::Result<Option<Profile>> {
        match self.profile(profile_id(account))? {
            Some(known) if known.account == account => {
                self.sign_in(account, &known.name, now).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// Keeps the names the portal said of `account`, for a sign-in while it cannot be reached.
    pub(crate) fn keep_names(&self, account: &str, names: &str) -> anyhow::Result<()> {
        let txn = self.db.begin_write()?;
        txn.open_table(PORTAL_NAMES)?.insert(account, names)?;
        txn.commit()?;
        Ok(())
    }

    /// The names the portal last said of `account`, if it ever did.
    pub(crate) fn names_of(&self, account: &str) -> anyhow::Result<Option<String>> {
        let txn = self.db.begin_read()?;
        let names = txn.open_table(PORTAL_NAMES)?;
        Ok(names.get(account)?.map(|names| names.value().to_owned()))
    }

    /// The default name for `display`, numbered until no one has it, taken for `id`.
    fn free_name(&self, txn: &WriteTransaction, display: &str, id: u64) -> anyhow::Result<String> {
        let mut names = txn.open_table(NAMES)?;
        let wanted = self.rules.default_name(display);
        let mut name = wanted.clone();
        let mut n = 2;
        while names.get(key(&name).as_str())?.is_some() {
            name = numbered(&wanted, n);
            n += 1;
        }
        names.insert(key(&name).as_str(), id)?;
        Ok(name)
    }

    /// The profile `id`, if there is one.
    pub fn profile(&self, id: u64) -> anyhow::Result<Option<Profile>> {
        let txn = self.db.begin_read()?;
        let profiles = txn.open_table(PROFILES)?;
        let record = profiles.get(id)?.map(|record| record.value().to_owned());
        record.map(|record| Profile::parse(id, &record)).transpose()
    }

    /// Give the profile `id` the name `name`, if the rules allow it and no one else has it.
    /// The old name is free again at once.
    pub fn rename(&self, id: u64, name: &str) -> anyhow::Result<Result<Profile, NameError>> {
        if let Err(refused) = self.rules.check(name) {
            return Ok(Err(refused));
        }
        let txn = self.db.begin_write()?;
        let profile = {
            let mut profiles = txn.open_table(PROFILES)?;
            let mut names = txn.open_table(NAMES)?;
            let record = profiles
                .get(id)?
                .map(|record| record.value().to_owned())
                .context("no such profile")?;
            let mut profile = Profile::parse(id, &record)?;
            let wanted = key(name);
            if names
                .get(wanted.as_str())?
                .is_some_and(|holder| holder.value() != id)
            {
                return Ok(Err(NameError::Taken));
            }
            let old = key(&profile.name);
            if names
                .get(old.as_str())?
                .is_some_and(|holder| holder.value() == id)
            {
                names.remove(old.as_str())?;
            }
            names.insert(wanted.as_str(), id)?;
            profile.name = name.to_owned();
            profiles.insert(id, profile.record().as_str())?;
            profile
        };
        txn.commit()?;
        Ok(Ok(profile))
    }

    /// Every profile, by id.
    pub fn profiles(&self) -> anyhow::Result<Vec<Profile>> {
        let txn = self.db.begin_read()?;
        let profiles = txn.open_table(PROFILES)?;
        profiles
            .iter()?
            .map(|entry| {
                let (id, record) = entry?;
                Profile::parse(id.value(), record.value())
            })
            .collect()
    }
}

/// The profile id of a portal account: the same on every server, top bit set.
pub fn profile_id(account: &str) -> u64 {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!("romevi-account:{account}").as_bytes());
    u64::from_be_bytes(digest[..size_of::<u64>()].try_into().expect("8 bytes")) | PROFILE_BIT
}

/// Text safe inside a record: no control character (tabs and line breaks become spaces), at
/// most [`MAX_FIELD`] characters.
fn plain(text: &str) -> String {
    text.chars()
        .take(MAX_FIELD)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// A new secret from the operating system's random source.
pub fn random_secret() -> anyhow::Result<[u8; SECRET_LEN]> {
    let mut bytes = [0; SECRET_LEN];
    getrandom::fill(&mut bytes).map_err(|error| anyhow!("no random bytes for a key: {error}"))?;
    Ok(bytes)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::store::profile_file::TestDisk;

    /// A file in the temporary folder, removed when dropped.
    pub(crate) struct TempFile(pub(crate) std::path::PathBuf);

    impl TempFile {
        pub(crate) fn new(what: &str) -> Self {
            let mut random = [0u8; 8];
            getrandom::fill(&mut random).unwrap();
            let name = format!("romevi-{what}-{}.redb", u64::from_le_bytes(random));
            Self(std::env::temp_dir().join(name))
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn a_first_sign_in_makes_a_profile_with_a_free_default_name() {
        let store = Store::in_memory();
        let first = store.sign_in("account-1", "Autumn Leaf", 100).unwrap();
        assert_eq!(first.name, "Autumn_Leaf");
        assert_eq!(first.id, profile_id("account-1"));
        let second = store.sign_in("account-2", "autumn leaf", 100).unwrap();
        assert_eq!(second.name, "autumn_leaf2");
        let back = store.sign_in("account-1", "New Display", 200).unwrap();
        assert_eq!(
            back,
            Profile {
                id: first.id,
                name: "Autumn_Leaf".into(),
                account: "account-1".into(),
                first_seen: 100,
                last_seen: 200,
            }
        );
        assert_eq!(store.profile(first.id).unwrap(), Some(back));
        assert_eq!(store.profiles().unwrap().len(), 2);
    }

    #[test]
    fn a_rename_is_checked_and_frees_the_old_name() {
        let store = Store::in_memory();
        let jesse = store.sign_in("account-j", "Jesse", 1).unwrap();
        let kim = store.sign_in("account-k", "Kim", 1).unwrap();
        assert_eq!(
            store.rename(kim.id, "JESSE").unwrap(),
            Err(NameError::Taken)
        );
        assert_eq!(
            store.rename(kim.id, "sh1t").unwrap(),
            Err(NameError::Blocked)
        );
        assert_eq!(store.rename(jesse.id, "Jay").unwrap().unwrap().name, "Jay");
        assert_eq!(
            store.rename(kim.id, "jesse").unwrap().unwrap().name,
            "jesse"
        );
        assert_eq!(store.rename(jesse.id, "Jay").unwrap().unwrap().name, "Jay");
        assert_eq!(store.rename(jesse.id, "JAY").unwrap().unwrap().name, "JAY");
        assert_eq!(store.profile(kim.id).unwrap().unwrap().name, "jesse");
        assert!(store.rename(42, "Nobody").is_err());
    }

    #[test]
    fn an_older_record_still_reads() {
        let profile = Profile::parse(9, "Lu\tlucia\t1\t2\taccount-7").unwrap();
        assert_eq!(
            profile,
            Profile {
                id: 9,
                name: "Lu".into(),
                account: "account-7".into(),
                first_seen: 1,
                last_seen: 2,
            }
        );
        assert_eq!(profile.record(), "Lu\t-\t1\t2\taccount-7");
        assert!(Profile::parse(9, "Lu\t-\t1\t2").is_err());
        assert!(Profile::parse(9, "Lu\t-\tone\t2\taccount-7").is_err());
        // The account field takes the rest of the line.
        assert_eq!(
            Profile::parse(9, "Lu\t-\t1\t2\ta\tb").unwrap().account,
            "a\tb"
        );
    }

    #[test]
    fn the_keys_survive_reopening() {
        let file = TempFile::new("keys");
        let (ticket, transport, auth) = {
            let store = Store::open(&file.0, Rules::default()).unwrap();
            (
                store.ticket_secret().unwrap(),
                store.transport_secret().unwrap(),
                store.auth_secret().unwrap(),
            )
        };
        let store = Store::open(&file.0, Rules::default()).unwrap();
        assert_eq!(store.ticket_secret().unwrap(), ticket);
        assert_eq!(store.transport_secret().unwrap(), transport);
        assert_ne!(transport, auth);
    }

    #[test]
    fn a_sign_in_needs_a_plain_account_id() {
        let store = Store::in_memory();
        for account in [String::new(), "a".repeat(65), "line\nbreak".into()] {
            assert!(
                store.sign_in(&account, "Someone", 1).is_err(),
                "{account:?}"
            );
        }
        assert!(store.profiles().unwrap().is_empty());
        assert!(store.sign_in(&"a".repeat(64), "Someone", 1).is_ok());
    }

    #[test]
    fn an_old_crews_table_goes_and_kept_keys_stay() {
        let file = TempFile::new("crews");
        {
            let db = Database::create(&file.0).unwrap();
            let txn = db.begin_write().unwrap();
            txn.open_table(CREWS)
                .unwrap()
                .insert("crew", "progress")
                .unwrap();
            txn.open_table(META)
                .unwrap()
                .insert(TICKET_KEY, [5u8; 32].as_slice())
                .unwrap();
            txn.commit().unwrap();
        }
        let store = Store::open(&file.0, Rules::default()).unwrap();
        assert_eq!(store.ticket_secret().unwrap(), [5; 32]);
        let txn = store.db.begin_read().unwrap();
        assert!(txn.open_table(CREWS).is_err());
    }

    #[test]
    fn portal_keys_are_kept() {
        let store = Store::in_memory();
        assert_eq!(store.portal_keys().unwrap(), None);
        store.save_portal_keys(b"{\"k1\":\"00\"}").unwrap();
        store.save_portal_keys(b"{}").unwrap();
        assert_eq!(store.portal_keys().unwrap(), Some(b"{}".to_vec()));
        assert_ne!(
            Store::in_memory().ticket_secret().unwrap(),
            store.ticket_secret().unwrap()
        );
    }

    /// A disk that does not answer holds up no sign-in, rename or ban; once it answers all is on
    /// it. A crash meanwhile leaves the file as it was. (The test holds the disk: what waited for it
    /// would never go on.)
    #[test]
    fn a_disk_that_stalls_holds_nobody_up() {
        let disk = TestDisk::default();
        let store = Store::on_disk(&disk);
        let known = store.sign_in("account-1", "Autumn", 100).unwrap();
        store.flush();

        let stall = disk.stall();
        assert_eq!(
            store.sign_in("account-1", "Autumn", 200).unwrap().id,
            known.id
        );
        let new = store.sign_in("account-2", "Autumn", 200).unwrap();
        assert_eq!(new.name, "Autumn2");
        store.rename(known.id, "Winter").unwrap().unwrap();
        let reason = bans::Reason::parse("spam").unwrap();
        store.ban_account(new.id, 0, &reason, 200, None).unwrap();
        assert!(store.is_banned(new.id, 201).unwrap());

        let crashed = Store::on_disk(&disk.as_after_a_crash());
        assert_eq!(crashed.profiles().unwrap(), std::slice::from_ref(&known));

        drop(stall);
        store.finish();
        let after = Store::on_disk(&disk.as_after_a_crash());
        assert_eq!(after.profile(known.id).unwrap().unwrap().name, "Winter");
        assert!(after.is_banned(new.id, 201).unwrap());
    }

    #[test]
    fn a_file_is_open_in_one_store_at_a_time() {
        let file = TempFile::new("twice");
        let store = Store::open(&file.0, Rules::default()).unwrap();
        assert!(Store::open(&file.0, Rules::default()).is_err());
        drop(store);
        assert!(Store::open(&file.0, Rules::default()).is_ok());
    }
}
