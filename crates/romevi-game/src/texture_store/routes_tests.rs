// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use std::collections::BTreeMap;

/// The game's own stores and alias tables at the start.
const GAME_STORES: u32 = 57;
const GAME_TABLES: u32 = 5;

/// A game that loads what it is given, as far as the steps can see.
struct Fake {
    gate: Result<(), Gate>,
    /// Per store: its path and its keys.
    stores: Vec<(String, Vec<u64>)>,
    /// Per alias table: its path.
    tables: Vec<String>,
    /// What each file holds, by path: store keys, or alias pairs.
    files: BTreeMap<String, Vec<u64>>,
    /// The game's own aliases and textures.
    aliases: BTreeMap<u64, u64>,
    textures: BTreeSet<u64>,
    /// Paths the loader refuses.
    refuses: BTreeSet<String>,
    loads: Vec<String>,
    truncates: Vec<u32>,
    device_moves: bool,
}

impl Fake {
    fn new() -> Self {
        Fake {
            gate: Ok(()),
            stores: (0..GAME_STORES)
                .map(|at| (format!("game{at}"), vec![]))
                .collect(),
            tables: (0..GAME_TABLES).map(|at| format!("game{at}")).collect(),
            files: BTreeMap::new(),
            aliases: BTreeMap::new(),
            textures: BTreeSet::new(),
            refuses: BTreeSet::new(),
            loads: Vec::new(),
            truncates: Vec::new(),
            device_moves: false,
        }
    }

    fn record(path: &str, count: usize) -> Record {
        Record {
            at: path.len() as u64 * 0x1000 + count as u64,
            path_hash: path.bytes().map(u32::from).sum(),
            count: count as u32,
        }
    }
}

impl Game for Fake {
    fn gate(&mut self) -> Result<(), Gate> {
        self.gate
    }
    fn counts(&mut self) -> (u32, u32) {
        (self.stores.len() as u32, self.tables.len() as u32)
    }
    fn store(&mut self, index: u32) -> Option<Record> {
        let (path, keys) = self.stores.get(index as usize)?;
        Some(Fake::record(path, keys.len()))
    }
    fn alias_table(&mut self, index: u32) -> Option<Record> {
        let path = self.tables.get(index as usize)?;
        Some(Fake::record(path, 0))
    }
    fn load_store(&mut self, path: &str) -> bool {
        self.loads.push(path.to_owned());
        if self.refuses.contains(path) {
            return false;
        }
        let keys = self.files[path].clone();
        self.stores.push((path.to_owned(), keys));
        true
    }
    fn load_alias(&mut self, path: &str) {
        self.loads.push(path.to_owned());
        self.tables.push(path.to_owned());
    }
    fn truncate(&mut self, mark: u32) {
        self.truncates.push(mark);
        self.stores.truncate((mark & 0xFFFF) as usize);
        self.tables.truncate((mark >> 16) as usize);
    }
    fn resolve(&mut self, key: u64) -> u64 {
        self.aliases.get(&key).copied().unwrap_or(key)
    }
    fn has(&mut self, key: u64) -> bool {
        let key = self.resolve(key);
        self.textures.contains(&key) || self.stores.iter().any(|(_, keys)| keys.contains(&key))
    }
    fn device_kept(&mut self) -> bool {
        !std::mem::take(&mut self.device_moves)
    }
}

/// One store of ours holding `keys`, known to the fake by its path.
fn store(fake: &mut Fake, path: &str, keys: &[u64]) -> StoreFile {
    fake.files.insert(path.to_owned(), keys.to_vec());
    StoreFile {
        path: path.to_owned(),
        keys: keys.to_vec(),
    }
}

fn binding(name: u64, content: u64, listed: bool) -> Binding {
    Binding {
        name,
        content,
        listed,
    }
}

/// Run steps until the routes ask for a table, write it as the client would, and run until
/// ready (or another answer): the last progress.
fn settle(
    routes: &mut Routes,
    fake: &mut Fake,
    stores: &[StoreFile],
    bindings: &[Binding],
) -> Progress {
    let mut written: Option<AliasFile> = None;
    for _ in 0..64 {
        let wanted = Wanted {
            stores,
            bindings,
            alias: written.as_ref(),
        };
        match routes.step(fake, &wanted, true) {
            Progress::Working => {}
            Progress::Write(pairs) => {
                let path = format!("ours{}.tdup", fake.loads.len());
                written = Some(AliasFile { path, pairs });
            }
            other => return other,
        }
    }
    panic!("the routes never settled");
}

/// The pairs of our alias table, as the last table written holds them.
fn bound(routes: &Routes) -> Vec<(u64, u64)> {
    routes
        .table
        .as_ref()
        .map(|(_, pairs)| pairs.clone())
        .unwrap_or_default()
}

#[test]
fn a_store_is_loaded_its_names_bound_and_the_index_rebuilt() {
    let mut fake = Fake::new();
    let stores = [store(&mut fake, "ours0.ttpf", &[0xC1, 0xC2])];
    let bindings = [binding(0xA1, 0xC1, false), binding(0xA2, 0xC2, false)];
    let mut routes = Routes::default();
    assert_eq!(
        settle(&mut routes, &mut fake, &stores, &bindings),
        Progress::Ready
    );
    assert_eq!(fake.stores.len() as u32, GAME_STORES + 1);
    assert_eq!(fake.tables.len() as u32, GAME_TABLES + 1);
    assert_eq!(bound(&routes), [(0xA1, 0xC1), (0xA2, 0xC2)]);
    // The index was rebuilt after the store and after the table, removing nothing.
    assert_eq!(
        fake.truncates,
        [
            GAME_TABLES << 16 | (GAME_STORES + 1),
            (GAME_TABLES + 1) << 16 | (GAME_STORES + 1)
        ]
    );
}

#[test]
fn nothing_is_asked_while_the_game_cannot_be_and_a_build_refusal_is_told() {
    let mut fake = Fake::new();
    let stores = [store(&mut fake, "ours0.ttpf", &[0xC1])];
    let wanted = Wanted {
        stores: &stores,
        bindings: &[],
        alias: None,
    };
    let mut routes = Routes::default();
    // The stores' device is another one, or graphics are not up: wait.
    fake.gate = Err(Gate::Wait);
    assert_eq!(routes.step(&mut fake, &wanted, true), Progress::Waiting);
    fake.gate = Err(Gate::Refused("not the build"));
    assert_eq!(
        routes.step(&mut fake, &wanted, true),
        Progress::Refused("not the build")
    );
    assert!(fake.loads.is_empty());
}

#[test]
fn a_store_the_game_refused_is_not_tried_again() {
    let mut fake = Fake::new();
    let stores = [store(&mut fake, "ours0.ttpf", &[0xC1])];
    fake.refuses.insert("ours0.ttpf".to_owned());
    let bindings = [binding(0xA1, 0xC1, false)];
    let mut routes = Routes::default();
    let progress = settle(&mut routes, &mut fake, &stores, &bindings);
    assert!(matches!(progress, Progress::Refused(_)), "{progress:?}");
    let wanted = Wanted {
        stores: &stores,
        bindings: &bindings,
        alias: None,
    };
    for _ in 0..3 {
        routes.step(&mut fake, &wanted, true);
    }
    assert_eq!(fake.loads, ["ours0.ttpf"]);
}

#[test]
fn a_changed_binding_takes_only_our_own_table_off_the_top() {
    let mut fake = Fake::new();
    let stores = [store(&mut fake, "ours0.ttpf", &[0xC1, 0xC2])];
    let mut routes = Routes::default();
    settle(
        &mut routes,
        &mut fake,
        &stores,
        &[binding(0xA1, 0xC1, false)],
    );
    let ours = fake.tables.len() as u32 - 1;
    fake.truncates.clear();
    let progress = settle(
        &mut routes,
        &mut fake,
        &stores,
        &[binding(0xA1, 0xC2, false)],
    );
    assert_eq!(progress, Progress::Ready);
    // Ours went (the mark keeps every table below it and every store), the new one came.
    assert_eq!(fake.truncates[0], ours << 16 | (GAME_STORES + 1));
    assert_eq!(fake.tables.len() as u32, GAME_TABLES + 1);
    assert_eq!(
        &fake.tables[..GAME_TABLES as usize],
        &Fake::new().tables[..]
    );
    assert_eq!(bound(&routes), [(0xA1, 0xC2)]);
}

#[test]
fn a_table_of_the_game_above_ours_means_a_restart() {
    let mut fake = Fake::new();
    let stores = [store(&mut fake, "ours0.ttpf", &[0xC1, 0xC2])];
    let mut routes = Routes::default();
    settle(
        &mut routes,
        &mut fake,
        &stores,
        &[binding(0xA1, 0xC1, false)],
    );
    fake.tables.push("the game's own, later".to_owned());
    let progress = settle(
        &mut routes,
        &mut fake,
        &stores,
        &[binding(0xA1, 0xC2, false)],
    );
    assert_eq!(progress, Progress::Restart);
    assert_eq!(fake.tables.len() as u32, GAME_TABLES + 2);
}

#[test]
fn what_the_game_unloaded_is_loaded_and_bound_again() {
    let mut fake = Fake::new();
    let stores = [store(&mut fake, "ours0.ttpf", &[0xC1])];
    let bindings = [binding(0xA1, 0xC1, false)];
    let mut routes = Routes::default();
    settle(&mut routes, &mut fake, &stores, &bindings);
    // The game's session content ends: everything above its mark goes.
    fake.truncate(GAME_TABLES << 16 | GAME_STORES);
    assert_eq!(
        settle(&mut routes, &mut fake, &stores, &bindings),
        Progress::Ready
    );
    assert_eq!(fake.stores.len() as u32, GAME_STORES + 1);
    assert_eq!(fake.tables.len() as u32, GAME_TABLES + 1);
    assert_eq!(routes.stores(), 1);
}

#[test]
fn a_name_the_game_has_is_bound_only_when_listed_and_an_alias_binds_its_target() {
    let mut fake = Fake::new();
    let stores = [store(&mut fake, "ours0.ttpf", &[0xC1, 0xC2, 0xC3])];
    fake.textures.extend([0xB1, 0xB2, 0xF0]);
    fake.aliases.insert(0xB3, 0xF0);
    let bindings = [
        binding(0xB1, 0xC1, false),
        binding(0xB2, 0xC2, true),
        binding(0xB3, 0xC3, true),
    ];
    let mut routes = Routes::default();
    assert_eq!(
        settle(&mut routes, &mut fake, &stores, &bindings),
        Progress::Ready
    );
    assert_eq!(bound(&routes), [(0xB2, 0xC2), (0xF0, 0xC3)]);
}

#[test]
fn a_name_whose_texture_is_in_no_store_loaded_waits() {
    let mut fake = Fake::new();
    let stores = [store(&mut fake, "ours0.ttpf", &[0xC1])];
    let bindings = [binding(0xA1, 0xC1, false), binding(0xA2, 0xC9, false)];
    let mut routes = Routes::default();
    settle(&mut routes, &mut fake, &stores, &bindings);
    assert_eq!(bound(&routes), [(0xA1, 0xC1)]);
}

#[test]
fn after_sixteen_stores_the_game_must_restart() {
    let mut fake = Fake::new();
    let stores: Vec<StoreFile> = (0..=MAX_STORE_LOADS as u64)
        .map(|at| store(&mut fake, &format!("ours{at}.ttpf"), &[0xC0 + at]))
        .collect();
    let mut routes = Routes::default();
    assert_eq!(
        settle(&mut routes, &mut fake, &stores, &[]),
        Progress::Restart
    );
    assert_eq!(routes.stores(), MAX_STORE_LOADS);
}

#[test]
fn a_device_changed_by_the_load_is_put_back_and_the_load_kept() {
    let mut fake = Fake::new();
    let stores = [store(&mut fake, "ours0.ttpf", &[0xC1])];
    fake.device_moves = true;
    let mut routes = Routes::default();
    assert_eq!(
        settle(&mut routes, &mut fake, &stores, &[]),
        Progress::Ready
    );
    assert_eq!(routes.stores(), 1);
}

#[test]
fn paths_the_loader_misreads_are_refused() {
    assert_eq!(
        checked_path("R:/stores/0a1b2c3d4e5f6071.ttpf"),
        Some("R:/stores/0a1b2c3d4e5f6071.ttpf")
    );
    assert_eq!(checked_path("R:/stores/12_34.ttpf"), None);
    assert_eq!(
        checked_path("R:/stores/a_34.ttpf"),
        Some("R:/stores/a_34.ttpf")
    );
    assert_eq!(checked_path(&"a".repeat(MAX_PATH + 1)), None);
    let mut fake = Fake::new();
    let stores = [store(&mut fake, "R:/9_9.ttpf", &[0xC1])];
    let mut routes = Routes::default();
    assert!(matches!(
        settle(&mut routes, &mut fake, &stores, &[]),
        Progress::Refused(_)
    ));
    assert!(fake.loads.is_empty());
}
