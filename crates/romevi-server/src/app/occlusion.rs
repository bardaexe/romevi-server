// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The baked occlusion map (`romevi_session::occlusion`), read when the server starts and
//! handed to the world's sight (`crate::world::sight::map`).
//!
//! The owner's own bake wins: `occlusion_map` names its file (`occlusion.rvo` beside server.toml
//! when it names none; no file is no error). Without one, a server with a license takes the map
//! ROME VI publishes on the portal (`occlusion_published`, on): what the portal says of it is
//! checked first (the format), the file against its SHA-256, and its header against the game
//! build the portal names. It is kept in `db/` and fetched again only when the portal's
//! changes. A file that is refused is said and the server runs without a map: nothing is hidden
//! by a map it does not have.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use romevi_session::occlusion::{FORMAT, OcclusionMap, decode};

use super::Hub;
use crate::config::{Place, Setting, Takes, Value, place};
use crate::portal::{Portal, PublishedMap};
use crate::world::sight::cells::Cells;
use crate::world::sight::map::Map;
use crate::world::sight::scene::Ground;

/// The owner's own bake: a path, beside server.toml when relative.
pub(crate) const MAP_FILE: &str = "occlusion_map";
/// Whether to take the map ROME VI publishes when there is no bake of the owner's.
pub(crate) const PUBLISHED: &str = "occlusion_published";
/// Room for the shared cache of the map's rays round a pair, in megabytes.
pub(crate) const CACHE: &str = "visibility_cache_mb";
/// The owner's bake when `occlusion_map` names none.
pub(crate) const DEFAULT_FILE: &str = "occlusion.rvo";
/// Where the published map is kept, beside server.toml.
const PUBLISHED_FILE: &str = "db/occlusion-published.rvo";
pub(crate) const DEFAULT_CACHE_MB: u64 = 64;
pub(crate) const MAX_CACHE_MB: u64 = 1024;
/// The bytes of a megabyte, for what the log says.
const MEGABYTE: usize = 1 << 20;

/// The map's settings, read when the server starts.
pub(crate) const SETTINGS: &[Setting] = &[
    start(
        MAP_FILE,
        place("visibility", "occlusion_map"),
        Takes::Text,
        Value::Text(DEFAULT_FILE),
    ),
    start(
        PUBLISHED,
        place("visibility", "occlusion_published"),
        Takes::Switch,
        Value::Switch(true),
    ),
    start(
        CACHE,
        place("visibility", "cache_mb"),
        Takes::Whole(0, MAX_CACHE_MB, " megabytes"),
        Value::Whole(DEFAULT_CACHE_MB),
    ),
];

const fn start(name: &'static str, place: Place, takes: Takes, default: Value) -> Setting {
    Setting::start(name, place, takes, default, module_path!())
}

/// What server.toml says of the map.
struct Options {
    own: PathBuf,
    published: bool,
    cache_mb: usize,
    kept: PathBuf,
}

impl crate::Server {
    /// The baked occlusion map: the owner's bake beside server.toml (in `directory`), else the
    /// one the portal publishes (with `portal`), fetched on a thread of its own.
    pub fn load_occlusion_map(&self, directory: &Path, portal: Option<Arc<Portal>>) {
        self.shared.load_occlusion(directory, portal);
    }
}

impl Hub {
    /// The map at start: the owner's bake if there is one, else (with `portal`) the published
    /// one, fetched on a thread of its own so the server does not wait for it.
    pub(crate) fn load_occlusion(self: &Arc<Self>, directory: &Path, portal: Option<Arc<Portal>>) {
        let options = self.occlusion_options(directory);
        if let Some(read) = own(&options.own) {
            match read {
                Ok(map) => {
                    self.install_map(map, "the owner's bake", options.cache_mb);
                    return;
                }
                Err(why) => warn!(
                    "server",
                    "{}: {why}; looking for the published map instead",
                    options.own.display()
                ),
            }
        }
        let Some(portal) = portal.filter(|_| options.published) else {
            return;
        };
        let hub = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("occlusion-map".into())
            .spawn(move || hub.load_published(&portal, &options));
        if let Err(error) = started {
            warn!("server", "the published occlusion map: {error}");
        }
    }

    fn occlusion_options(&self, directory: &Path) -> Options {
        let convars = self.convars.read().map(|c| c.clone()).unwrap_or_default();
        let value = |name: &str| convars.get(name).map(|value| value.trim().to_owned());
        let own = value(MAP_FILE).filter(|path| !path.is_empty());
        Options {
            own: directory.join(own.as_deref().unwrap_or(DEFAULT_FILE)),
            published: value(PUBLISHED)
                .and_then(|value| crate::config::switch(&value))
                .unwrap_or(true),
            cache_mb: value(CACHE)
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(DEFAULT_CACHE_MB)
                .min(MAX_CACHE_MB) as usize,
            kept: directory.join(PUBLISHED_FILE),
        }
    }

    fn load_published(&self, portal: &Portal, options: &Options) {
        let published = match portal.published_occlusion_map() {
            Ok(Some(published)) => published,
            Ok(None) => {
                info!("server", "the portal publishes no occlusion map yet");
                return;
            }
            Err(error) => {
                warn!("server", "the published occlusion map: {error:#}");
                return;
            }
        };
        if published.format != FORMAT {
            warn!(
                "server",
                "the published occlusion map is format {}; this server reads {FORMAT}: update the server",
                published.format
            );
            return;
        }
        let bytes = match std::fs::read(&options.kept) {
            Ok(bytes) if published.matches(&bytes) => bytes,
            _ => match portal.fetch_occlusion_map(&published) {
                Ok(bytes) => {
                    keep(&options.kept, &bytes);
                    bytes
                }
                Err(error) => {
                    warn!("server", "the published occlusion map: {error:#}");
                    return;
                }
            },
        };
        match checked(&bytes, &published) {
            Ok(map) => {
                let source = format!("the published map v{}", published.version);
                self.install_map(map, &source, options.cache_mb);
            }
            Err(why) => warn!("server", "the published occlusion map: {why}"),
        }
    }

    /// `map` in the world's sight from now, with a cache of `cache_mb`.
    pub(crate) fn install_map(&self, map: OcclusionMap, source: &str, cache_mb: usize) {
        let map = Map::of(map);
        let cells = Cells::of(cache_mb);
        info!(
            "server",
            "occlusion map: {source} · {} tiles · {} MB · ray cache {} MB · game build {}",
            map.known_tiles(),
            map.bytes().div_ceil(MEGABYTE),
            cells.as_ref().map_or(0, Cells::bytes) / MEGABYTE,
            hex(&map.build)
        );
        let ground = Ground {
            map: Some(Arc::new(map)),
            cells: cells.map(Arc::new),
            source: source.to_owned(),
        };
        self.world(|world| world.sight.set_ground(ground));
    }
}

/// The owner's bake at `path`: none when there is no file.
fn own(path: &Path) -> Option<Result<OcclusionMap, String>> {
    match std::fs::read(path) {
        Ok(bytes) => Some(decode(&bytes).map_err(|why| why.to_string())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => Some(Err(error.to_string())),
    }
}

/// The published map's file read and checked against the build the portal names.
pub(crate) fn checked(bytes: &[u8], published: &PublishedMap) -> Result<OcclusionMap, String> {
    let map = decode(bytes).map_err(|why| why.to_string())?;
    let build = hex(&map.build);
    if build != published.build {
        return Err(format!(
            "baked from game build {build}, the portal says {}",
            published.build
        ));
    }
    Ok(map)
}

/// The published map kept for the next start; a failure only costs a download.
fn keep(path: &Path, bytes: &[u8]) {
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(path, bytes));
    if let Err(error) = written {
        warn!("server", "keeping the published occlusion map: {error}");
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
