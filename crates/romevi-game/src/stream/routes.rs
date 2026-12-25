// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which way a streamed file goes to the game. The game is asked through [`Game`], so the
//! choice is tested against a fake game:
//!
//! - the game has no asset of that name and type: the file is **added** (registered with its
//!   module; an archetype file is then requested, so its models can be spawned), when its module
//!   has room for one more ([`Game::room`]; the game stops when a registration finds none);
//! - it has one, the resource lists the file in `replace`, and it is not loaded now: the game's
//!   slot is pointed at the file (**replaced**);
//! - it has one and it is loaded: nothing now, it applies after a **restart** of the game;
//! - it has one and the resource does not list it: **not listed**, nothing is touched.
//!
//! A file given stays given until the game ends, unless it is taken back: the game may ask for it
//! again at any time. The same file offered again is `Already`; another file under a name given is
//! `Differs`. What a stock slot held is kept before it is pointed at a file, and
//! [`Routes::take_back`] puts it there again while the asset is not loaded.

use std::collections::BTreeMap;

/// What the raw streamer made of a loose file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Raw {
    /// Its entry index (collection 0, so also its handle).
    pub index: u16,
    pub type_id: u32,
    pub hash32: u32,
    pub hash64: u64,
    pub resource: bool,
}

/// The game's streaming index of an asset.
pub type Slot = u32;

/// Where the game reads an asset from: what a slot holds of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The file's handle: a collection and an entry of it.
    pub handle: u32,
    /// Whether the file is a resource.
    pub resource: bool,
}

impl From<&Raw> for Entry {
    fn from(raw: &Raw) -> Self {
        Self {
            handle: u32::from(raw.index),
            resource: raw.resource,
        }
    }
}

/// Why the game did not take a file: words for the log.
pub type Refusal = &'static str;

/// Why a new file of a module with no free slot is refused: it is never registered.
pub const NO_ROOM: Refusal = "the game has no room for another archetype file";

/// The game, as the routes need it.
pub trait Game {
    /// Make the raw streamer know the loose file at `path`.
    fn bind(&mut self, path: &str) -> Result<Raw, Refusal>;
    /// The game's own asset of the file's name and type, if it has one.
    fn find(&mut self, raw: &Raw) -> Result<Option<Slot>, Refusal>;
    /// Whether the asset is loaded now (true when the game cannot tell).
    fn loaded(&mut self, slot: Slot) -> bool;
    /// How many more files the module of the file's type can register; `u32::MAX` for a module
    /// that is not counted.
    fn room(&mut self, raw: &Raw) -> Result<u32, Refusal>;
    /// Register the file with its module (route 2): its new slot.
    fn add(&mut self, raw: &Raw) -> Result<Slot, Refusal>;
    /// What a slot holds now.
    fn entry(&mut self, slot: Slot) -> Result<Entry, Refusal>;
    /// Point a slot at a file (route 3, and the way back). Only while the asset is not loaded.
    fn point(&mut self, slot: Slot, entry: Entry) -> Result<(), Refusal>;
    /// Request a registered archetype file permanently, so its models can be spawned.
    fn request_archetypes(&mut self, slot: Slot) -> Result<(), Refusal>;
}

/// A file offered to the game.
#[derive(Clone, Copy, Debug)]
pub struct Offer<'a> {
    /// The game's name of the asset, with its kind (`ztd:garage_sign`): one file per key.
    pub key: &'a str,
    /// Its content hash.
    pub hash: &'a str,
    /// Where it is, as the game opens it.
    pub path: &'a str,
    /// Listed in its resource's `replace`.
    pub replace: bool,
    /// An archetype file: requested after it is added.
    pub archetypes: bool,
}

/// What became of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// A new asset of the game.
    Added,
    /// It stands in for the game's own.
    Replaced,
    /// The same file was given before.
    Already,
    /// Another file of that name was given before: this one applies after a restart.
    Differs,
    /// The game's own is loaded: this one applies after a restart.
    Restart,
    /// The game has its own of that name and the resource does not list the file in `replace`.
    NotListed,
    /// The game would not take it.
    Refused(Refusal),
}

impl Outcome {
    /// Whether the file is live in the game.
    pub fn live(self) -> bool {
        matches!(self, Outcome::Added | Outcome::Replaced | Outcome::Already)
    }

    /// Whether it waits for a restart of the game.
    pub fn after_restart(self) -> bool {
        matches!(self, Outcome::Differs | Outcome::Restart)
    }

    /// Words for the log.
    pub fn words(self) -> &'static str {
        match self {
            Outcome::Added => "added",
            Outcome::Replaced => "in use in place of the game's own",
            Outcome::Already => "already given",
            Outcome::Differs => "another file of that name is in use until the game restarts",
            Outcome::Restart => "the game's own is loaded; this applies after a restart",
            Outcome::NotListed => "the game has its own of that name; `replace` does not list it",
            Outcome::Refused(why) => why,
        }
    }
}

/// What has been given to the game, by key.
#[derive(Debug, Default)]
pub struct Routes {
    given: BTreeMap<String, (String, Slot)>,
    /// What the stock slots held before they were pointed at a file, by key.
    own: BTreeMap<String, Entry>,
}

/// What became of a stock slot taken back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    /// It holds the game's own file again.
    Own,
    /// The asset is loaded: it stays the server's until the game let it go.
    Loaded,
    /// Nothing of the game's own was replaced under that name.
    Nothing,
    /// The game would not take its own file back.
    Refused(Refusal),
}

impl Routes {
    /// Give `offer` to `game` by the route its slot calls for.
    pub fn offer(&mut self, game: &mut dyn Game, offer: &Offer<'_>) -> Outcome {
        let key = offer.key.to_ascii_lowercase();
        if let Some((hash, _)) = self.given.get(&key) {
            return if hash == offer.hash {
                Outcome::Already
            } else {
                Outcome::Differs
            };
        }
        let raw = match game.bind(offer.path) {
            Ok(raw) => raw,
            Err(why) => return Outcome::Refused(why),
        };
        let (slot, outcome) = match game.find(&raw) {
            Err(why) => return Outcome::Refused(why),
            Ok(None) => match game.room(&raw).and_then(|room| added(game, &raw, room)) {
                Ok(slot) => (slot, Outcome::Added),
                Err(why) => return Outcome::Refused(why),
            },
            Ok(Some(_)) if !offer.replace => return Outcome::NotListed,
            Ok(Some(slot)) if game.loaded(slot) => return Outcome::Restart,
            Ok(Some(slot)) => match self.replace(game, &key, slot, &raw) {
                Ok(()) => (slot, Outcome::Replaced),
                Err(why) => return Outcome::Refused(why),
            },
        };
        // Given from here: the game may ask for it whatever happens next.
        self.given.insert(key, (offer.hash.to_owned(), slot));
        if offer.archetypes
            && outcome == Outcome::Added
            && let Err(why) = game.request_archetypes(slot)
        {
            return Outcome::Refused(why);
        }
        outcome
    }

    /// Point the stock `slot` at the file, what it held kept.
    fn replace(
        &mut self,
        game: &mut dyn Game,
        key: &str,
        slot: Slot,
        raw: &Raw,
    ) -> Result<(), Refusal> {
        let own = game.entry(slot)?;
        game.point(slot, raw.into())?;
        self.own.insert(key.to_owned(), own);
        Ok(())
    }

    /// Put the game's own file back in the stock slot of `key`, unless the asset is loaded. The
    /// key is free again after it.
    pub fn take_back(&mut self, game: &mut dyn Game, key: &str) -> Back {
        let key = key.to_ascii_lowercase();
        let (Some((_, slot)), Some(own)) = (self.given.get(&key), self.own.get(&key)) else {
            return Back::Nothing;
        };
        if game.loaded(*slot) {
            return Back::Loaded;
        }
        if let Err(why) = game.point(*slot, *own) {
            return Back::Refused(why);
        }
        self.given.remove(&key);
        self.own.remove(&key);
        Back::Own
    }

    /// Whether the asset of the file at `path` is loaded now: nothing when the game has none.
    pub fn loaded(&self, game: &mut dyn Game, path: &str) -> Option<bool> {
        let raw = game.bind(path).ok()?;
        let slot = game.find(&raw).ok()??;
        Some(game.loaded(slot))
    }

    /// How many files were given.
    pub fn given(&self) -> usize {
        self.given.len()
    }
}

/// Registers `raw` when its module has `room`; never when it has none.
fn added(game: &mut dyn Game, raw: &Raw, room: u32) -> Result<Slot, Refusal> {
    if room == 0 {
        return Err(NO_ROOM);
    }
    game.add(raw)
}
