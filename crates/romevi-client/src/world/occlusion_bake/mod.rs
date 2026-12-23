// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The occlusion map's bake: a developer switch, for an owner's own game on their own local
//! server. No order, no wire, nothing sent anywhere.
//!
//! `ROMEVI_OCCLUSION_BAKE=<x0>,<y0>,<x1>,<y1>,<flags>,<options>` bakes the tiles that cover that
//! rectangle (world metres) with rays of those `flags` and `options` (the in-game probes say
//! which hit the world's static geometry only); `ROMEVI_OCCLUSION_SEE_THROUGH=<hash>,<hash>`
//! names the materials sight goes through (in hex or decimal). Tile by tile: the game's focus is
//! moved there and its collision asked for, and once it is loaded and has stayed loaded for
//! [`SETTLE`], the tile is baked ([`bake`]) a few rows a frame and written alone ([`store`]), so
//! a bake that stops goes on where it stopped. When every tile is there they are joined into
//! `occlusion.rvo` in `occlusion-bake` under ROME VI's home folder: the file the owner puts
//! beside server.toml. Every step is logged; how the game's collision streams for a far focus
//! needs checking in the game.
pub(crate) mod bake;
pub(crate) mod probe;
mod run;
pub(crate) mod store;
mod switch;

#[cfg(test)]
mod tests;

use std::sync::Mutex;
use std::time::Duration;

use romevi_session::occlusion::{BUILD_BYTES, Build};

use crate::game::{Game, native};
use run::{Baking, Step};
pub(crate) use switch::asked;

/// The switch that starts a bake.
pub(super) const SWITCH: &str = "ROMEVI_OCCLUSION_BAKE";
/// The switch that names the see-through materials.
pub(super) const SEE_THROUGH: &str = "ROMEVI_OCCLUSION_SEE_THROUGH";
/// The bake's folder under ROME VI's home folder.
const FOLDER: &str = "occlusion-bake";
/// How long a tile's collision must stay loaded before it is baked.
pub(crate) const SETTLE: Duration = Duration::from_millis(500);
/// The rows of a tile one frame bakes.
pub(super) const ROWS_PER_FRAME: usize = 2;
/// How high the focus is put over a tile, in metres: the game streams round it.
pub(super) const FOCUS_HEIGHT: f32 = 50.0;

static BAKING: Mutex<Option<Baking>> = Mutex::new(None);

/// The game's build: the first bytes of its executable's SHA-256.
fn build() -> Option<Build> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(std::env::current_exe().ok()?).ok()?;
    let digest = Sha256::digest(&bytes);
    let mut build = [0; BUILD_BYTES];
    build.copy_from_slice(&digest[..BUILD_BYTES]);
    Some(build)
}

/// The bake the switches ask for, set up once; none without one.
fn start() -> Option<Baking> {
    let settings = crate::platform::settings::text;
    let (area, kind) = match asked(
        settings(SWITCH).as_deref(),
        settings(SEE_THROUGH).as_deref(),
    ) {
        Ok(asked) => asked?,
        Err(why) => {
            tracing::warn!("occlusion bake: {why}");
            return None;
        }
    };
    let folder = crate::platform::settings::home()?.join(FOLDER);
    let Some(build) = build() else {
        tracing::warn!("occlusion bake: the game's executable could not be read for its build");
        return None;
    };
    tracing::info!(
        "occlusion bake: tiles {:?} to {:?} into {} ({} see-through materials)",
        area.low,
        area.high,
        folder.display(),
        kind.see_through.len()
    );
    Some(Baking {
        area,
        kind,
        folder,
        build,
        step: Step::Over,
    })
}

/// Once a frame: the bake's next step, while the switch asks for one.
pub(crate) fn tick(game: &Game) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        if let Some(mut baking) = start() {
            baking.step = run::next(&baking);
            if let Ok(mut held) = BAKING.lock() {
                *held = Some(baking);
            }
        }
    });
    let Ok(mut held) = BAKING.lock() else {
        return;
    };
    let Some(baking) = held.as_mut() else {
        return;
    };
    let step = std::mem::replace(&mut baking.step, Step::Over);
    baking.step = run::advance(game, baking, step);
    if matches!(baking.step, Step::Over) {
        game.run(native!("CLEAR_FOCUS"), &[]);
        *held = None;
    }
}
