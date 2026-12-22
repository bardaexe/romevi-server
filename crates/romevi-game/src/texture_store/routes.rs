// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game is asked to do with our texture stores and our alias table, one step a frame.
//! The game is asked through [`Game`], so the steps are tested against a fake game:
//!
//! 1. **Gate**: the game must be the build the addresses are for, with its graphics up and the
//!    stores' device the `g:` one; otherwise wait (or, for the build, refuse).
//! 2. **Load** one store not loaded yet, and require that the game took it. A store the game
//!    refused is never tried again; after [`MAX_STORE_LOADS`] loads in one run the game must
//!    restart.
//! 3. **Survey** each name the bindings need: the key the game's own alias tables give it, and
//!    whether the game has a texture of it. A name is surveyed before our table binds it, so
//!    the answer is the game's own.
//! 4. **Bind**: the pairs `(key, content key)` follow from the survey. When they differ from
//!    the table loaded, the client writes the new table ([`Progress::Write`]); once it is
//!    written, our old table is taken off the top (only ours, and only when it is the top one),
//!    the new one is loaded, and the game rebuilds its index.
//! 5. **Watch**: once a second, are our stores and our table still where we left them? The game
//!    removes everything above its own mark when its session content ends; what is gone is
//!    loaded and bound again.
//!
//! Stores are never unloaded: a texture no longer wanted loses its binding and stays in its file.

use std::collections::{BTreeMap, BTreeSet};

/// The most stores of ours one run of the game loads; after that it must restart.
pub const MAX_STORE_LOADS: usize = 16;
/// The most names surveyed in one step.
const SURVEY_PER_STEP: usize = 256;
/// The longest path the game's loader takes (its buffer is 0xFB bytes).
pub const MAX_PATH: usize = 250;

/// Why the game did not do something: words for the log.
pub type Refusal = &'static str;

/// Whether the game can be asked now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    /// Not yet (graphics not up, the stores' device another one): ask again later.
    Wait,
    /// Never in this game (not the build the addresses are for, tables that make no sense).
    Refused(Refusal),
}

/// Where the game keeps one of its stores or alias tables: its record and the hash of the path
/// it was loaded by (0 for an alias table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub at: u64,
    pub path_hash: u32,
    pub count: u32,
}

/// The game, as the steps need it. Every call runs under the game's mount mutex.
pub trait Game {
    /// Whether the game can be asked now.
    fn gate(&mut self) -> Result<(), Gate>;
    /// How many stores and alias tables are loaded.
    fn counts(&mut self) -> (u32, u32);
    /// The store at `index`, if there is one.
    fn store(&mut self, index: u32) -> Option<Record>;
    /// The alias table at `index`, if there is one.
    fn alias_table(&mut self, index: u32) -> Option<Record>;
    /// Load the store at `path`: whether the loader said it took it.
    fn load_store(&mut self, path: &str) -> bool;
    /// Load the alias table at `path`.
    fn load_alias(&mut self, path: &str);
    /// Remove the stores and alias tables above `mark` and rebuild the index.
    fn truncate(&mut self, mark: u32);
    /// The key `key` stands for after the game's alias tables.
    fn resolve(&mut self, key: u64) -> u64;
    /// Whether the game finds a texture by `key`.
    fn has(&mut self, key: u64) -> bool;
    /// Whether the stores' device is still the `g:` one; it is put back when it is not.
    fn device_kept(&mut self) -> bool;
}

/// A store file of ours: where it is, and the content keys it holds (sorted).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreFile {
    pub path: String,
    pub keys: Vec<u64>,
}

/// A name to bind: its key, the content key it is to show, and whether its resource listed it
/// (`replace`, or the server's map): only a listed name may take a key the game has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub name: u64,
    pub content: u64,
    pub listed: bool,
}

/// An alias table the client wrote: where it is and the pairs in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AliasFile {
    pub path: String,
    pub pairs: Vec<(u64, u64)>,
}

/// What the client wants in the game.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    pub stores: &'a [StoreFile],
    pub bindings: &'a [Binding],
    /// The last table the client wrote, if any.
    pub alias: Option<&'a AliasFile>,
}

/// Where the work stands after a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    /// The game cannot be asked yet.
    Waiting,
    /// The game refused (the build, or a store it would not take).
    Refused(Refusal),
    /// The client is to write an alias table of these pairs, sorted by key.
    Write(Vec<(u64, u64)>),
    /// A step was taken; more follow.
    Working,
    /// Everything wanted is in the game.
    Ready,
    /// The game must restart for the rest (another table above ours, or too many stores).
    Restart,
}

/// A store or table of ours the game holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held {
    index: u32,
    record: Record,
}

/// The game's own answer for a name: the key its aliases give, and whether it has a texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Survey {
    target: u64,
    has: bool,
}

/// What has been done in this run of the game.
#[derive(Debug, Default)]
pub struct Routes {
    stores: BTreeMap<String, Held>,
    refused: BTreeSet<String>,
    loads: usize,
    table: Option<(Held, Vec<(u64, u64)>)>,
    survey: BTreeMap<u64, Survey>,
    shadowed: BTreeSet<u64>,
}

impl Routes {
    /// One step towards `wanted`; `watch` when a second has passed since the last watch.
    pub fn step(&mut self, game: &mut dyn Game, wanted: &Wanted<'_>, watch: bool) -> Progress {
        if let Err(gate) = game.gate() {
            return match gate {
                Gate::Wait => Progress::Waiting,
                Gate::Refused(why) => Progress::Refused(why),
            };
        }
        if watch {
            self.watch(game);
        }
        if let Some(progress) = self.load_next(game, wanted.stores) {
            return progress;
        }
        if !self.survey(game, wanted.bindings) {
            return Progress::Working;
        }
        let pairs = self.pairs(wanted);
        let bound = self
            .table
            .as_ref()
            .map_or(&[][..], |(_, bound)| bound.as_slice());
        if bound == pairs.as_slice() {
            return self.settled();
        }
        match wanted.alias {
            Some(file) if file.pairs == pairs => self.bind(game, file),
            _ => Progress::Write(pairs),
        }
    }

    /// Ready, unless a store was refused.
    fn settled(&self) -> Progress {
        if self.refused.is_empty() {
            Progress::Ready
        } else {
            Progress::Refused("the game would not take a texture store")
        }
    }

    /// Forget what the game no longer holds where we left it.
    fn watch(&mut self, game: &mut dyn Game) {
        let before = self.stores.len();
        self.stores
            .retain(|_, held| game.store(held.index) == Some(held.record));
        if self.stores.len() != before {
            tracing::warn!(
                "textures: the game unloaded {} of our stores",
                before - self.stores.len()
            );
        }
        if let Some((held, _)) = self.table
            && game.alias_table(held.index) != Some(held.record)
        {
            tracing::warn!("textures: the game unloaded our alias table");
            self.table = None;
        }
    }

    /// Load the next store not loaded, if there is one: the step's progress then.
    fn load_next(&mut self, game: &mut dyn Game, stores: &[StoreFile]) -> Option<Progress> {
        let next = stores.iter().find(|store| {
            !self.stores.contains_key(&store.path) && !self.refused.contains(&store.path)
        })?;
        if self.loads >= MAX_STORE_LOADS {
            return Some(Progress::Restart);
        }
        self.loads += 1;
        match load(game, next) {
            Ok(held) => {
                tracing::info!(
                    "textures: loaded {} ({} textures)",
                    next.path,
                    next.keys.len()
                );
                self.stores.insert(next.path.clone(), held);
                // The load cleared the game's index: rebuild it now, removing nothing.
                let (stores, tables) = game.counts();
                game.truncate(mark(tables, stores));
                Some(Progress::Working)
            }
            Err(why) => {
                tracing::warn!("textures: {}: {why}", next.path);
                self.refused.insert(next.path.clone());
                Some(Progress::Refused(why))
            }
        }
    }

    /// Ask the game about the names not asked about yet (a few each step): whether every name
    /// has been asked about.
    fn survey(&mut self, game: &mut dyn Game, bindings: &[Binding]) -> bool {
        let new = bindings
            .iter()
            .map(|binding| binding.name)
            .filter(|name| !self.survey.contains_key(name));
        let names: Vec<u64> = new.take(SURVEY_PER_STEP + 1).collect();
        let done = names.len() <= SURVEY_PER_STEP;
        for &name in names.iter().take(SURVEY_PER_STEP) {
            let survey = Survey {
                target: game.resolve(name),
                has: game.has(name),
            };
            self.survey.insert(name, survey);
        }
        done
    }

    /// The pairs the bindings make now: a name surveyed, whose texture is in a store loaded.
    fn pairs(&mut self, wanted: &Wanted<'_>) -> Vec<(u64, u64)> {
        let loaded: BTreeSet<u64> = wanted
            .stores
            .iter()
            .filter(|store| self.stores.contains_key(&store.path))
            .flat_map(|store| store.keys.iter().copied())
            .collect();
        let mut pairs = Vec::new();
        for binding in wanted.bindings {
            let Some(survey) = self.survey.get(&binding.name) else {
                continue;
            };
            if !loaded.contains(&binding.content) {
                continue;
            }
            if survey.has && !binding.listed {
                if self.shadowed.insert(binding.name) {
                    tracing::warn!(
                        "textures: the game has its own {:#018x}; `replace` does not list it",
                        binding.name
                    );
                }
                continue;
            }
            if survey.target != binding.name {
                tracing::debug!("textures: {:#018x} bound through its target", binding.name);
            }
            pairs.push((survey.target, binding.content));
        }
        sorted(pairs)
    }

    /// Put the table `file` in the game in place of ours.
    fn bind(&mut self, game: &mut dyn Game, file: &AliasFile) -> Progress {
        let (stores, tables) = game.counts();
        if let Some((held, _)) = self.table {
            if held.index + 1 != tables {
                tracing::warn!("textures: the game loaded an alias table above ours");
                return Progress::Restart;
            }
            game.truncate(mark(held.index, stores));
            self.table = None;
        }
        let Some(path) = checked_path(&file.path) else {
            return Progress::Refused("the alias table's path is not one the game takes");
        };
        let (_, before) = game.counts();
        game.load_alias(path);
        let (stores, after) = game.counts();
        let record = game.alias_table(before);
        let (true, Some(record)) = (after == before + 1, record) else {
            tracing::warn!("textures: the game did not load our alias table");
            return Progress::Refused("the game would not take the alias table");
        };
        game.truncate(mark(after, stores));
        tracing::info!("textures: bound {} names", file.pairs.len());
        self.table = Some((
            Held {
                index: before,
                record,
            },
            file.pairs.clone(),
        ));
        self.settled()
    }

    /// How many stores of ours the game holds.
    pub fn stores(&self) -> usize {
        self.stores.len()
    }
}

/// Load `store` and check that the game took it as it is.
fn load(game: &mut dyn Game, store: &StoreFile) -> Result<Held, Refusal> {
    let path = checked_path(&store.path).ok_or("the store's path is not one the game takes")?;
    let first = *store.keys.first().ok_or("the store holds no texture")?;
    let (before, _) = game.counts();
    let took = game.load_store(path);
    if !game.device_kept() {
        tracing::warn!("textures: the game's stores' device changed while loading; put back");
    }
    let (after, _) = game.counts();
    if !took || after != before + 1 {
        return Err("the game would not take the texture store");
    }
    let record = game
        .store(before)
        .ok_or("the game's new store is not readable")?;
    if record.count as usize != store.keys.len() {
        return Err("the game read another count of textures from the store");
    }
    if !game.has(first) {
        return Err("the game does not find the store's textures");
    }
    Ok(Held {
        index: before,
        record,
    })
}

/// `path` when the game's loader takes it: not too long, and no underscore with digits on both
/// sides (the loader reads that as a part of the texture keys and traps on most values).
pub fn checked_path(path: &str) -> Option<&str> {
    let bytes = path.as_bytes();
    let digit_around = bytes
        .windows(3)
        .any(|three| three[1] == b'_' && three[0].is_ascii_digit() && three[2].is_ascii_digit());
    (path.len() <= MAX_PATH && !path.contains('\0') && !digit_around).then_some(path)
}

/// The game's mark of `tables` alias tables and `stores` stores.
fn mark(tables: u32, stores: u32) -> u32 {
    tables << 16 | stores
}

/// `pairs` sorted by key, the first of a key kept.
fn sorted(mut pairs: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    pairs.sort_by_key(|&(key, _)| key);
    pairs.dedup_by_key(|&mut (key, _)| key);
    pairs
}

#[cfg(test)]
#[path = "routes_tests.rs"]
mod tests;
