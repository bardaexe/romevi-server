// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The running resources' streamed assets: the rules a resource is loaded with, what keeps one
//! from starting beside the others, what the connections serve, and what the players' games
//! say about them.

use super::Host;
use crate::resources::assets::Heard;
use crate::resources::assets::problems::mebibytes;
use crate::resources::assets::scan::Scan;
use crate::resources::assets::{Published, Rules};
use crate::resources::catalog::{self, Bundle};
use romevi_session::assets::name::stem;
use romevi_session::assets::state::Report;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

/// The extension of a streamed texture.
const TEXTURE_EXTENSION: &str = "dds";
/// How an archetype file's path ends.
const TYPE_FILE: &str = ".ztyp";
/// The in-game class that draws text in the game's own fonts, as a script names it.
const SCREEN_TEXT: &[u8] = b"ScreenText";

impl Host {
    /// What the owner allows of streamed assets now.
    pub(super) fn asset_rules(&self) -> Rules {
        self.world
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .and_then(|shared| {
                shared
                    .convars
                    .read()
                    .ok()
                    .map(|convars| Rules::from_convars(&convars))
            })
            .unwrap_or_default()
    }

    /// Load `names` from the resources folder or the portal's copies, their assets checked
    /// with the owner's rules and the kept hashes.
    pub(super) fn load(&mut self, names: &[String]) -> catalog::Loaded {
        let rules = self.asset_rules();
        let mut scan = Scan {
            rules,
            cache: &mut self.hashes,
        };
        let loaded = catalog::load_with_assets(&self.root, names, &self.assets, &mut scan);
        self.old_manifests.tell(&loaded.bundles);
        loaded
    }

    /// Why `bundle` cannot start beside the running resources for its assets: a game name
    /// another running resource or a server mod streams with other content, or the server's
    /// totals. A server mod it needs and the server does not have is one too.
    pub(super) fn asset_clash(&self, bundle: &Bundle) -> Option<String> {
        let mods = self.server_mods();
        let missing = |id: &&String| !mods.mods.iter().any(|one| one.row.id == **id);
        if let Some(id) = bundle.manifest.needs_mods.iter().find(missing) {
            return Some(format!(
                "it needs the server mod `{id}`, which is not in mods.toml (needs_mods)"
            ));
        }
        if bundle.streamed.is_empty() {
            return None;
        }
        let rules = self.asset_rules();
        let streamed = super::mods::streamed(&mods);
        let mut claimed: BTreeMap<String, (&str, &str)> = BTreeMap::new();
        let (mut weight, mut count) = (0u64, 0usize);
        for (owner, files) in &streamed {
            for scanned in files {
                let key = scanned.file.game_key();
                claimed.insert(key, (owner.as_str(), scanned.file.hash.as_str()));
                weight += scanned.file.size;
                count += 1;
            }
        }
        for running in self
            .running_bundles()
            .filter(|b| b.info.name != bundle.info.name)
        {
            for scanned in &running.streamed {
                claimed.insert(
                    scanned.file.game_key(),
                    (running.info.name.as_str(), scanned.file.hash.as_str()),
                );
                weight += scanned.file.size;
                count += 1;
            }
        }
        for scanned in &bundle.streamed {
            if let Some((owner, hash)) = claimed.get(&scanned.file.game_key())
                && *hash != scanned.file.hash
            {
                return Some(format!(
                    "{} would be the same game asset as a file of {owner}, with different \
                     content; rename one",
                    scanned.file.path
                ));
            }
            weight += scanned.file.size;
            count += 1;
        }
        if weight > rules.max_total {
            return Some(format!(
                "every resource's assets together would weigh {}; this server streams at most {}",
                mebibytes(weight),
                mebibytes(rules.max_total)
            ));
        }
        (count > rules.max_files).then(|| {
            format!(
                "every resource's assets together would be {count} files; this server streams at \
                 most {}",
                rules.max_files
            )
        })
    }

    /// The bundles of the resources that run now.
    fn running_bundles(&self) -> impl Iterator<Item = &Bundle> {
        let active = self.runtime.names();
        self.bundles
            .iter()
            .filter(move |bundle| active.contains(&bundle.info.name))
    }

    /// What the running resources have that a game in single player cannot take in as it runs.
    fn needs_start(&self) -> Vec<&'static str> {
        let mods = self.server_mods();
        let of_mods = mods.mods.iter().flat_map(|one| &one.files);
        let of_mods = of_mods
            .filter(|file| file.leaf.to_lowercase().ends_with(TYPE_FILE))
            .count();
        let type_files = self
            .running_bundles()
            .flat_map(|bundle| &bundle.streamed)
            .filter(|scanned| scanned.file.path.ends_with(TYPE_FILE))
            .count();
        let screen_text = self
            .running_bundles()
            .flat_map(|bundle| &bundle.scripts.files)
            .any(|(path, bytes)| {
                path.ends_with(romevi_script::manifest::SCRIPT_EXTENSION)
                    && bytes.windows(SCREEN_TEXT.len()).any(|at| at == SCREEN_TEXT)
            });
        let mut whys = crate::world::wishes::needs_start(of_mods + type_files, screen_text);
        if mods.programs() > 0 {
            whys.push(super::mods::NEEDS_START);
        }
        whys
    }

    /// Tells the players' launchers what the running resources and the radio want of players, when
    /// it changed; a list too long is said once.
    pub(super) fn publish_wishes(&mut self) {
        let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        let manifests: Vec<crate::world::wishes::Manifest<'_>> = self
            .running_bundles()
            .map(|bundle| {
                let manifest = &bundle.manifest;
                let name = bundle.info.name.as_str();
                (name, &manifest.permissions[..], &manifest.ui_sites[..])
            })
            .collect();
        let mut told = crate::world::wishes::told(&manifests, &shared.radio_station());
        told.needs_start = self.needs_start();
        let Ok(mut slot) = shared.wishes.write() else {
            return;
        };
        if **slot == told {
            return;
        }
        if told.left_out > 0 {
            warn!(
                "resource",
                "the resources want {} permissions and sites more than the {} players are asked \
                 about; those are never allowed",
                told.left_out,
                romevi_session::permission::MAX_WISHES
            );
        }
        *slot = Arc::new(told);
    }

    /// Hands the running resources' assets to the connections (which serve `ASSETS` and
    /// `ASSET`) when they changed; every game says where it is again.
    pub(super) fn publish_assets(&mut self) {
        let mods = self.server_mods();
        let of_resources = self
            .running_bundles()
            .filter(|bundle| !bundle.streamed.is_empty())
            .map(|bundle| bundle.info.version_hash.clone());
        let key: Vec<String> = std::iter::once(mods.mark.clone())
            .chain(of_resources)
            .collect();
        if self.assets_published.as_ref() == Some(&key) {
            return;
        }
        // The mods first, in the order their owner gave them.
        let streamed = super::mods::streamed(&mods);
        let of_mods = streamed
            .iter()
            .map(|(name, files)| (name.as_str(), files.as_slice()));
        let of_resources = self
            .running_bundles()
            .map(|bundle| (bundle.info.name.as_str(), bundle.streamed.as_slice()));
        let running: Vec<(&str, &[_])> = of_mods.chain(of_resources).collect();
        let published = match Published::build(running, super::mods::extra(&mods)) {
            Ok(published) => published,
            Err(error) => {
                error!(
                    "resource",
                    "the running resources' assets could not be listed: {error}"
                );
                Published::default()
            }
        };
        let kept: Vec<std::path::PathBuf> = self
            .running_bundles()
            .flat_map(|bundle| bundle.streamed.iter().map(|scanned| scanned.disk.clone()))
            .collect();
        self.hashes.save(&kept);
        if let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade) {
            if let Ok(mut slot) = shared.streamed.write() {
                *slot = Arc::new(published);
            }
            if let Ok(mut states) = shared.asset_states.lock() {
                states.reset();
            }
            // The world is told only of a change: most publishes change no texture.
            let textures = self.streamed_textures();
            if textures != self.textures_told {
                let (names, listed) = textures.clone();
                shared.dispatch(shared.world(|world| world.textures.streamed(names, &listed)));
                self.textures_told = textures;
            }
        }
        self.assets_published = Some(key);
    }

    /// The names of the textures (`.dds`) the running resources stream, and each one a
    /// manifest's `replace` lists, with its resource.
    fn streamed_textures(&self) -> (BTreeSet<String>, Vec<(String, String)>) {
        let mut names = BTreeSet::new();
        let mut listed = Vec::new();
        for bundle in self.running_bundles() {
            for scanned in &bundle.streamed {
                if scanned.file.extension() != TEXTURE_EXTENSION {
                    continue;
                }
                let name = stem(scanned.file.leaf());
                if scanned.file.replace {
                    listed.push((bundle.info.name.clone(), name.clone()));
                }
                names.insert(name);
            }
        }
        (names, listed)
    }

    /// `source`'s game says where it is with the assets: kept for `Assets.GetState`, and the
    /// resources hear a game that became ready or refused.
    pub(super) fn assets_state(&mut self, source: u64, report: Report) {
        let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        let heard = match shared.asset_states.lock() {
            Ok(mut states) => states.report(source, report, Instant::now()),
            Err(_) => return,
        };
        match heard {
            Some(Heard::Ready) => {
                self.runtime
                    .fire("Assets.OnReady", &[serde_json::json!(source)]);
            }
            Some(Heard::Failed(failure)) => {
                self.mods_failed(source, failure);
                self.runtime.fire(
                    "Assets.OnFailed",
                    &[serde_json::json!(source), serde_json::json!(failure.word())],
                );
            }
            None => {}
        }
    }

    /// The player left: what their game said is forgotten.
    pub(super) fn forget_assets(&self, player: u64) {
        if let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade)
            && let Ok(mut states) = shared.asset_states.lock()
        {
            states.forget(player);
        }
    }
}
