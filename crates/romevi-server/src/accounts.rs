// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Player profiles, kept in one `redb` database file on the server.
//!
//! - A profile belongs to one ROME VI portal account ([`crate::auth`]): its
//!   id comes from the account's id, the same on every server. It holds the
//!   in-game name (unique here, checked by [`names`]), the portal account id
//!   and when they were first and last seen. What a player looks like in the
//!   world (any ped model) is up to the server's resources, not the profile.
//! - The ticket key ([`crate::ticket::Key`]) and the sign-in key
//!   ([`crate::auth`]) are made on first start and kept here, with the
//!   portal's published sign-in keys from the last start.
//!
//! Records are short tab-separated text, so the file stays readable with the
//! server's own commands and needs no serialization crate.

use std::path::Path;

use anyhow::{Context, bail};
use redb::{Database, ReadableTable, TableDefinition};

use crate::names::{self, NameError, Rules};
use crate::ticket::Key;
pub(crate) mod moderation;

const PROFILES: TableDefinition<u64, &str> = TableDefinition::new("profiles");
const NAMES: TableDefinition<&str, u64> = TableDefinition::new("names");
/// Story Co-op progress older servers kept; deleted on open.
const CREWS: TableDefinition<&str, &str> = TableDefinition::new("crews");
const META: TableDefinition<&str, &[u8]> = TableDefinition::new("meta");
const TICKET_KEY: &str = "ticket_key";
const AUTH_SECRET: &str = "auth_secret";
const TRANSPORT_SECRET: &str = "transport_secret";
const PORTAL_KEYS: &str = "portal_keys";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// The profile id ([`profile_id`] of the account).
    pub id: u64,
    pub name: String,
    /// The ROME VI portal account id.
    pub account: String,
    /// Unix seconds.
    pub first_seen: u64,
    pub last_seen: u64,
}

impl Profile {
    /// The second field held a Story character on older servers; it is
    /// written as `-` and ignored when read.
    fn record(&self) -> String {
        format!(
            "{}\t-\t{}\t{}\t{}",
            self.name,
            self.first_seen,
            self.last_seen,
            plain(&self.account)
        )
    }

    fn parse(id: u64, record: &str) -> anyhow::Result<Self> {
        let mut f = record.splitn(5, '\t');
        let (Some(name), Some(_), Some(first), Some(last), Some(account)) =
            (f.next(), f.next(), f.next(), f.next(), f.next())
        else {
            bail!("profile {id}: damaged record");
        };
        Ok(Self {
            id,
            name: name.to_owned(),
            account: account.to_owned(),
            first_seen: first.parse()?,
            last_seen: last.parse()?,
        })
    }
}

pub struct Store {
    db: Database,
    rules: Rules,
}

impl Store {
    /// Open the database at `path`, making it (and the ticket key) if new.
    pub fn open(path: &Path, rules: Rules) -> anyhow::Result<Self> {
        let db = Database::create(path).with_context(|| format!("opening {}", path.display()))?;
        Self::ready(db, rules)
    }

    #[cfg(test)]
    pub(crate) fn in_memory() -> Self {
        let db = Database::builder()
            .create_with_backend(redb::backends::InMemoryBackend::new())
            .expect("memory database");
        Self::ready(db, Rules::default()).expect("tables")
    }

    fn ready(db: Database, rules: Rules) -> anyhow::Result<Self> {
        let write = db.begin_write()?;
        {
            moderation::ready(&write)?;
            write.open_table(PROFILES)?;
            write.open_table(NAMES)?;
            write.delete_table(CREWS)?;
            let mut meta = write.open_table(META)?;
            for name in [TICKET_KEY, AUTH_SECRET, TRANSPORT_SECRET] {
                if meta.get(name)?.is_none() {
                    meta.insert(name, Key::random()?.bytes().as_slice())?;
                }
            }
        }
        write.commit()?;
        Ok(Self { db, rules })
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    /// The key tickets are signed with.
    pub fn ticket_key(&self) -> anyhow::Result<Key> {
        let read = self.db.begin_read()?;
        let meta = read.open_table(META)?;
        let bytes = meta.get(TICKET_KEY)?.context("no ticket key")?;
        let bytes: [u8; 32] = bytes.value().try_into().context("ticket key length")?;
        Ok(Key::from_bytes(bytes))
    }

    /// The secret half of the server's sign-in key ([`crate::auth`]).
    pub fn auth_secret(&self) -> anyhow::Result<[u8; 32]> {
        let read = self.db.begin_read()?;
        let meta = read.open_table(META)?;
        let bytes = meta.get(AUTH_SECRET)?.context("no sign-in key")?;
        bytes.value().try_into().context("sign-in key length")
    }

    /// The seed of the server's own key (Ed25519): its QUIC certificate is made from it at
    /// each start, and its fingerprint is the server key the portal lists and games pin. Made
    /// at the first start and kept, like the sign-in key.
    pub fn transport_secret(&self) -> anyhow::Result<[u8; 32]> {
        let read = self.db.begin_read()?;
        let meta = read.open_table(META)?;
        let bytes = meta.get(TRANSPORT_SECRET)?.context("no server key")?;
        bytes.value().try_into().context("server key length")
    }

    /// The portal's sign-in keys as last fetched (JSON), if any.
    pub fn portal_keys(&self) -> anyhow::Result<Option<Vec<u8>>> {
        let read = self.db.begin_read()?;
        let meta = read.open_table(META)?;
        Ok(meta.get(PORTAL_KEYS)?.map(|v| v.value().to_vec()))
    }

    pub fn save_portal_keys(&self, json: &[u8]) -> anyhow::Result<()> {
        let write = self.db.begin_write()?;
        write.open_table(META)?.insert(PORTAL_KEYS, json)?;
        write.commit()?;
        Ok(())
    }

    /// A player the portal vouched for: their profile, made with a free
    /// default name (from `display_name`) on their first sign-in here.
    pub fn sign_in(&self, account: &str, display_name: &str, now: u64) -> anyhow::Result<Profile> {
        if account.is_empty() || account.len() > 64 || account.chars().any(char::is_control) {
            bail!("not a portal account id");
        }
        let id = profile_id(account);
        let write = self.db.begin_write()?;
        let profile = {
            let mut profiles = write.open_table(PROFILES)?;
            let mut taken = write.open_table(NAMES)?;
            let known = profiles.get(id)?.map(|r| r.value().to_owned());
            let profile = match known {
                Some(record) => Profile {
                    last_seen: now,
                    ..Profile::parse(id, &record)?
                },
                None => {
                    let wanted = self.rules.default_name(display_name);
                    let mut name = wanted.clone();
                    let mut n = 2;
                    while taken.get(names::key(&name).as_str())?.is_some() {
                        name = names::numbered(&wanted, n);
                        n += 1;
                    }
                    taken.insert(names::key(&name).as_str(), id)?;
                    Profile {
                        id,
                        name,
                        account: plain(account),
                        first_seen: now,
                        last_seen: now,
                    }
                }
            };
            if profile.account != account {
                bail!("profile {id} belongs to another account");
            }
            profiles.insert(id, profile.record().as_str())?;
            profile
        };
        write.commit()?;
        Ok(profile)
    }

    pub fn profile(&self, id: u64) -> anyhow::Result<Option<Profile>> {
        let read = self.db.begin_read()?;
        let profiles = read.open_table(PROFILES)?;
        profiles
            .get(id)?
            .map(|r| Profile::parse(id, r.value()))
            .transpose()
    }

    /// Give a player a new name, if it is allowed and free.
    pub fn rename(&self, id: u64, name: &str) -> anyhow::Result<Result<Profile, NameError>> {
        if let Err(refused) = self.rules.check(name) {
            return Ok(Err(refused));
        }
        let write = self.db.begin_write()?;
        let result = {
            let mut profiles = write.open_table(PROFILES)?;
            let mut taken = write.open_table(NAMES)?;
            let record = profiles
                .get(id)?
                .map(|r| r.value().to_owned())
                .context("no such profile")?;
            let mut profile = Profile::parse(id, &record)?;
            let owner = taken.get(names::key(name).as_str())?.map(|v| v.value());
            if owner.is_some_and(|owner| owner != id) {
                Err(NameError::Taken)
            } else {
                taken.remove(names::key(&profile.name).as_str())?;
                taken.insert(names::key(name).as_str(), id)?;
                profile.name = name.to_owned();
                profiles.insert(id, profile.record().as_str())?;
                Ok(profile)
            }
        };
        write.commit()?;
        Ok(result)
    }

    /// Every profile, for the server's own listing.
    pub fn profiles(&self) -> anyhow::Result<Vec<Profile>> {
        let read = self.db.begin_read()?;
        let profiles = read.open_table(PROFILES)?;
        let mut out = Vec::new();
        for entry in profiles.iter()? {
            let (id, record) = entry?;
            out.push(Profile::parse(id.value(), record.value())?);
        }
        Ok(out)
    }
}

/// The profile id of a portal account: the same on every server, top bit set.
pub fn profile_id(account: &str) -> u64 {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!("romevi-account:{account}").as_bytes());
    u64::from_be_bytes(digest[..8].try_into().expect("8 bytes")) | (1 << 63)
}

/// Text safe inside a record: no tabs or line breaks, at most 128 characters.
fn plain(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(128)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_sign_in_makes_a_profile_with_a_free_name() {
        let store = Store::in_memory();
        let first = store.sign_in("account-1", "Autumn Leaf", 100).unwrap();
        assert_eq!(first.name, "Autumn_Leaf");
        assert_eq!(first.id, profile_id("account-1"));
        let second = store.sign_in("account-2", "autumn leaf", 100).unwrap();
        assert_eq!(
            second.name, "autumn_leaf2",
            "names clash without regard to case"
        );
        let again = store.sign_in("account-1", "New Display", 200).unwrap();
        assert_eq!(
            (again.name.as_str(), again.first_seen, again.last_seen),
            ("Autumn_Leaf", 100, 200)
        );
        assert_eq!(again.account, "account-1");
        assert_eq!(store.profiles().unwrap().len(), 2);
    }

    #[test]
    fn a_rename_is_checked_and_frees_the_old_name() {
        let store = Store::in_memory();
        let one = store.sign_in("account-1", "Jesse", 0).unwrap().id;
        let two = store.sign_in("account-2", "Kim", 0).unwrap().id;
        assert_eq!(store.rename(two, "JESSE").unwrap(), Err(NameError::Taken));
        assert_eq!(store.rename(two, "sh1t").unwrap(), Err(NameError::Blocked));
        assert_eq!(
            store.rename(one, "Jay").unwrap().map(|p| p.name),
            Ok("Jay".to_owned())
        );
        assert_eq!(
            store.rename(two, "jesse").unwrap().map(|p| p.name),
            Ok("jesse".to_owned())
        );
        assert_eq!(
            store.rename(one, "Jay").unwrap().map(|p| p.name),
            Ok("Jay".to_owned()),
            "keeping one's own name is fine"
        );
    }

    #[test]
    fn a_record_from_an_older_server_still_reads() {
        let old = Profile::parse(7, "Lu\tlucia\t1\t2\taccount-7").unwrap();
        assert_eq!(
            (
                old.name.as_str(),
                old.first_seen,
                old.last_seen,
                old.account.as_str()
            ),
            ("Lu", 1, 2, "account-7")
        );
        assert_eq!(old.record(), "Lu\t-\t1\t2\taccount-7");
    }

    #[test]
    fn the_ticket_key_survives_reopening() {
        let path =
            std::env::temp_dir().join(format!("romevi-accounts-test-{}.redb", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let key = Store::open(&path, Rules::default())
            .unwrap()
            .ticket_key()
            .unwrap();
        let again = Store::open(&path, Rules::default())
            .unwrap()
            .ticket_key()
            .unwrap();
        assert_eq!(key.bytes(), again.bytes());
        // The server key too: the same fingerprint at every start.
        let seed = Store::open(&path, Rules::default())
            .unwrap()
            .transport_secret()
            .unwrap();
        let again = Store::open(&path, Rules::default())
            .unwrap()
            .transport_secret()
            .unwrap();
        assert_eq!(seed, again);
        assert_ne!(
            seed,
            Store::open(&path, Rules::default())
                .unwrap()
                .auth_secret()
                .unwrap()
        );
        let _ = std::fs::remove_file(&path);
    }
}
