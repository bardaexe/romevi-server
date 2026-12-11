//! Player profiles and co-op crews, kept in one `redb` database file on the
//! server.
//!
//! - A profile belongs to one ROME VI portal account ([`crate::auth`]): its
//!   id comes from the account's id, the same on every server. It holds the
//!   in-game name (unique here, checked by [`names`]), the character they
//!   chose, the portal account id and when they were first and last seen.
//! - A crew is two profiles that play the Story together: where in the story
//!   they are (the Story part of `STATE` as the server last sent it) and when
//!   they last played. Game saves stay on the players' PCs; this is all the
//!   server keeps.
//! - The ticket key ([`crate::ticket::Key`]) and the sign-in key
//!   ([`crate::auth`]) are made on first start and kept here, with the
//!   portal's published sign-in keys from the last start.
//!
//! Records are short tab-separated text, so the file stays readable with the
//! server's own commands and needs no serialization crate.

use std::path::Path;

use anyhow::{Context, bail};
use romevi_session::StoryCharacter;
use redb::{Database, ReadableTable, TableDefinition};

use crate::names::{self, NameError, Rules};
use crate::ticket::Key;
pub(crate) mod moderation;

const PROFILES: TableDefinition<u64, &str> = TableDefinition::new("profiles");
const NAMES: TableDefinition<&str, u64> = TableDefinition::new("names");
const CREWS: TableDefinition<&str, &str> = TableDefinition::new("crews");
const META: TableDefinition<&str, &[u8]> = TableDefinition::new("meta");
const TICKET_KEY: &str = "ticket_key";
const AUTH_SECRET: &str = "auth_secret";
const PORTAL_KEYS: &str = "portal_keys";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// The profile id ([`profile_id`] of the account).
    pub id: u64,
    pub name: String,
    pub character: Option<StoryCharacter>,
    /// The ROME VI portal account id.
    pub account: String,
    /// Unix seconds.
    pub first_seen: u64,
    pub last_seen: u64,
}

impl Profile {
    fn record(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}",
            self.name,
            StoryCharacter::wire(self.character),
            self.first_seen,
            self.last_seen,
            plain(&self.account)
        )
    }

    fn parse(id: u64, record: &str) -> anyhow::Result<Self> {
        let mut f = record.splitn(5, '\t');
        let (Some(name), Some(character), Some(first), Some(last), Some(account)) = (f.next(), f.next(), f.next(), f.next(), f.next())
        else {
            bail!("profile {id}: damaged record");
        };
        Ok(Self {
            id,
            name: name.to_owned(),
            character: character_of(character).with_context(|| format!("profile {id}: character"))?,
            account: account.to_owned(),
            first_seen: first.parse()?,
            last_seen: last.parse()?,
        })
    }
}

/// Two players' shared Story progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crew {
    /// The two profile ids, smaller first.
    pub members: [u64; 2],
    /// The Story part of `STATE` as the server last sent it.
    pub story: String,
    /// Unix seconds.
    pub last_played: u64,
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
        let db = Database::builder().create_with_backend(redb::backends::InMemoryBackend::new()).expect("memory database");
        Self::ready(db, Rules::default()).expect("tables")
    }

    fn ready(db: Database, rules: Rules) -> anyhow::Result<Self> {
        let write = db.begin_write()?;
        {
            moderation::ready(&write)?;
            write.open_table(PROFILES)?;
            write.open_table(NAMES)?;
            write.open_table(CREWS)?;
            let mut meta = write.open_table(META)?;
            for name in [TICKET_KEY, AUTH_SECRET] {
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
                Some(record) => Profile { last_seen: now, ..Profile::parse(id, &record)? },
                None => {
                    let wanted = self.rules.default_name(display_name);
                    let mut name = wanted.clone();
                    let mut n = 2;
                    while taken.get(names::key(&name).as_str())?.is_some() {
                        name = names::numbered(&wanted, n);
                        n += 1;
                    }
                    taken.insert(names::key(&name).as_str(), id)?;
                    Profile { id, name, character: None, account: plain(account), first_seen: now, last_seen: now }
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
        profiles.get(id)?.map(|r| Profile::parse(id, r.value())).transpose()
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
            let record = profiles.get(id)?.map(|r| r.value().to_owned()).context("no such profile")?;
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

    /// Record the character a player chose (`None`: let the server pick).
    pub fn choose(&self, id: u64, character: Option<StoryCharacter>) -> anyhow::Result<Profile> {
        let write = self.db.begin_write()?;
        let profile = {
            let mut profiles = write.open_table(PROFILES)?;
            let record = profiles.get(id)?.map(|r| r.value().to_owned()).context("no such profile")?;
            let profile = Profile { character, ..Profile::parse(id, &record)? };
            profiles.insert(id, profile.record().as_str())?;
            profile
        };
        write.commit()?;
        Ok(profile)
    }

    pub fn crew(&self, a: u64, b: u64) -> anyhow::Result<Option<Crew>> {
        let read = self.db.begin_read()?;
        let crews = read.open_table(CREWS)?;
        let members = pair(a, b);
        crews.get(crew_key(members).as_str())?.map(|r| parse_crew(members, r.value())).transpose()
    }

    /// Keep where a crew is in the story.
    pub fn save_crew(&self, a: u64, b: u64, story: &str, now: u64) -> anyhow::Result<()> {
        if story.contains(['\t', '\n', '\r']) || story.len() > 512 {
            bail!("story progress not storable");
        }
        let write = self.db.begin_write()?;
        {
            let mut crews = write.open_table(CREWS)?;
            crews.insert(crew_key(pair(a, b)).as_str(), format!("{now}\t{story}").as_str())?;
        }
        write.commit()?;
        Ok(())
    }

    /// Forget crews not played for `max_idle` seconds; how many went.
    pub fn prune_crews(&self, now: u64, max_idle: u64) -> anyhow::Result<usize> {
        let write = self.db.begin_write()?;
        let gone = {
            let mut crews = write.open_table(CREWS)?;
            let mut old = Vec::new();
            for entry in crews.iter()? {
                let (key, value) = entry?;
                let last: u64 = value.value().split('\t').next().unwrap_or("0").parse().unwrap_or(0);
                if now.saturating_sub(last) > max_idle {
                    old.push(key.value().to_owned());
                }
            }
            for key in &old {
                crews.remove(key.as_str())?;
            }
            old.len()
        };
        write.commit()?;
        Ok(gone)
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

fn pair(a: u64, b: u64) -> [u64; 2] {
    [a.min(b), a.max(b)]
}

fn crew_key([a, b]: [u64; 2]) -> String {
    format!("{a:x}-{b:x}")
}

fn parse_crew(members: [u64; 2], record: &str) -> anyhow::Result<Crew> {
    let (last, story) = record.split_once('\t').context("damaged crew record")?;
    Ok(Crew { members, story: story.to_owned(), last_played: last.parse()? })
}

fn character_of(field: &str) -> anyhow::Result<Option<StoryCharacter>> {
    match field {
        "jason" => Ok(Some(StoryCharacter::Jason)),
        "lucia" => Ok(Some(StoryCharacter::Lucia)),
        "-" => Ok(None),
        other => bail!("unknown character {other:?}"),
    }
}

/// Text safe inside a record: no tabs or line breaks, at most 128 characters.
fn plain(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(128).collect()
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
        assert_eq!(second.name, "autumn_leaf2", "names clash without regard to case");
        let again = store.sign_in("account-1", "New Display", 200).unwrap();
        assert_eq!((again.name.as_str(), again.first_seen, again.last_seen), ("Autumn_Leaf", 100, 200));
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
        assert_eq!(store.rename(one, "Jay").unwrap().map(|p| p.name), Ok("Jay".to_owned()));
        assert_eq!(store.rename(two, "jesse").unwrap().map(|p| p.name), Ok("jesse".to_owned()));
        assert_eq!(store.rename(one, "Jay").unwrap().map(|p| p.name), Ok("Jay".to_owned()), "keeping one's own name is fine");
    }

    #[test]
    fn the_chosen_character_is_kept() {
        let store = Store::in_memory();
        let lu = store.sign_in("account-5", "Lu", 0).unwrap().id;
        store.choose(lu, Some(StoryCharacter::Lucia)).unwrap();
        assert_eq!(store.profile(lu).unwrap().unwrap().character, Some(StoryCharacter::Lucia));
        assert!(store.profile(6).unwrap().is_none());
    }

    #[test]
    fn crews_keep_progress_and_old_ones_are_pruned() {
        let store = Store::in_memory();
        store.save_crew(9, 3, "prologue - jason jason", 1_000).unwrap();
        let crew = store.crew(3, 9).unwrap().unwrap();
        assert_eq!((crew.members, crew.story.as_str(), crew.last_played), ([3, 9], "prologue - jason jason", 1_000));
        store.save_crew(4, 5, "x", 5_000).unwrap();
        assert_eq!(store.prune_crews(5_000, 2_000).unwrap(), 1);
        assert!(store.crew(3, 9).unwrap().is_none());
        assert!(store.crew(5, 4).unwrap().is_some());
        assert!(store.save_crew(1, 2, "a\tb", 0).is_err());
    }

    #[test]
    fn the_ticket_key_survives_reopening() {
        let path = std::env::temp_dir().join(format!("romevi-accounts-test-{}.redb", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let key = Store::open(&path, Rules::default()).unwrap().ticket_key().unwrap();
        let again = Store::open(&path, Rules::default()).unwrap().ticket_key().unwrap();
        assert_eq!(key.bytes(), again.bytes());
        let _ = std::fs::remove_file(&path);
    }
}
