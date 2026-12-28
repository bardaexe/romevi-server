// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portraits, made by the game itself: its own portrait system (`_STREAMING_PRESET_*`, which
//! photographs the story's characters for its screens) photographs a person with the entry's look,
//! made for it out of sight and taken away afterwards. What it gives is a head and shoulders with
//! nothing behind them. Each look is photographed once a run of the
//! game and kept under a name of its own; one person sits at a time. Nothing leaves this PC.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use romevi_session::Look;
use serde_json::{Value, json};

use crate::game::{Game, entity, native};
use crate::world::look::Sitter;

/// The game's own preset for a character's portrait, and the texture's name in what it makes.
const PRESET: u32 = 0xE5D3_FEB6;
const TEXTURE: u32 = 0xA670_0457;
/// Which of the system's variants is asked for: 1 gave a portrait in seconds where 0 had given
/// none in twenty.
const VARIANT: u32 = 1;
/// How long a dressed person sits before it is photographed: its textures sharpen meanwhile.
const SETTLE: Duration = Duration::from_millis(1500);
/// How long a photograph may take before it is asked for again.
const ASK_AGAIN: Duration = Duration::from_secs(10);
/// How often a portrait the game lost is made again before its look keeps the outline.
const MOST_LOSSES: u32 = 2;
/// How long a look's portrait may take, from the order to its texture.
const PATIENCE: Duration = Duration::from_secs(60);
/// The names of our portraits: a mark of the framework's, and a number counted up.
const FIRST_NAME: u32 = 0x524F_4D00;
/// The most portraits a run of the game keeps: each is a texture of the game's.
const MOST: usize = 48;

/// A picture for a sprite: its key in the game's store and its texture's name.
pub(super) type Picture = (u64, u32);

/// A look's portrait in the game's store.
#[derive(Clone, Copy, Debug)]
struct Made {
    /// The name it was photographed under, and its texture's key.
    name: u32,
    key: u64,
}

/// A person having their portrait made.
struct Sitting {
    sitter: Sitter,
    since: Instant,
    /// When it was dressed.
    dressed: Option<Instant>,
    /// The name the photograph was asked for under, and when.
    asked: Option<(u32, Instant)>,
}

impl Sitting {
    /// How far it came, for the log.
    fn stands(&self) -> &'static str {
        match (self.dressed, self.asked) {
            _ if self.sitter.failed() => "the person could not be made",
            (None, _) => "the person was not dressed in time",
            (_, None) => "the game's portrait system took no order",
            (_, Some(_)) => "the game's portrait system gave no picture",
        }
    }
}

#[derive(Default)]
pub(super) struct Portraits {
    /// By look: its portrait, or none where this game could not make it.
    kept: HashMap<Look, Option<Made>>,
    sitting: Option<Sitting>,
    /// The names used up, and the portraits the game lost.
    named: u32,
    losses: u32,
    requested: bool,
}

impl Portraits {
    /// The portrait of `look`, once made.
    pub(super) fn of(&self, look: &Look) -> Option<Picture> {
        self.kept
            .get(look)
            .copied()
            .flatten()
            .map(|made| (made.key, TEXTURE))
    }

    /// Before the portraits are drawn: one the game no longer has is not drawn, and is made again.
    pub(super) fn check(&mut self, game: &Game) {
        let losses = &mut self.losses;
        self.kept.retain(|look, portrait| {
            let Some(made) = portrait else {
                return true;
            };
            if let Some(key) = texture(game, made.name) {
                made.key = key;
                return true;
            }
            *losses += 1;
            tracing::warn!(
                "switcher: the game lost the portrait of model {:016X} ({losses} so far)",
                look.model
            );
            *portrait = None;
            *losses > MOST_LOSSES
        });
    }

    /// One frame: the first of `wanted` without a portrait has it made, near `at`. A sitter whose
    /// look nobody wants any more goes.
    pub(super) fn step(&mut self, game: &Game, wanted: &[&Look], at: [f32; 3], now: Instant) {
        if let Some(sitting) = self.sitting.take() {
            if wanted.contains(&sitting.sitter.look()) {
                self.sitting = self.sit(game, sitting, at, now);
            } else {
                sitting.sitter.leave(game, now);
            }
            return;
        }
        let next = wanted.iter().find(|look| !self.kept.contains_key(**look));
        let Some(look) = next.filter(|_| self.kept.len() < MOST) else {
            return;
        };
        if !std::mem::replace(&mut self.requested, true) {
            game.run(native!("_STREAMING_PRESET_REQUEST"), &[json!(PRESET)]);
        }
        self.sitting = Some(Sitting {
            sitter: Sitter::new((*look).clone()),
            since: now,
            dressed: None,
            asked: None,
        });
    }

    /// One frame of a sitting; none once it is over, its portrait kept.
    fn sit(
        &mut self,
        game: &Game,
        mut sitting: Sitting,
        at: [f32; 3],
        now: Instant,
    ) -> Option<Sitting> {
        sitting.sitter.step(game, at, now);
        let late = now.saturating_duration_since(sitting.since) > PATIENCE;
        if late || sitting.sitter.failed() {
            tracing::warn!(
                "switcher: no portrait of model {:016X}: {}",
                sitting.sitter.look().model,
                sitting.stands()
            );
            return self.over(game, sitting, None, now);
        }
        let Some(ped) = sitting.sitter.ready() else {
            return Some(sitting);
        };
        let dressed = *sitting.dressed.get_or_insert(now);
        if now.saturating_duration_since(dressed) < SETTLE {
            return Some(sitting);
        }
        let made = sitting
            .asked
            .and_then(|(name, _)| Some((name, texture(game, name)?)));
        if let Some((name, key)) = made {
            tracing::info!(
                "switcher: a portrait of model {:016X} in {} ms",
                sitting.sitter.look().model,
                now.saturating_duration_since(sitting.since).as_millis()
            );
            return self.over(game, sitting, Some(Made { name, key }), now);
        }
        let waited = |(_, at): (u32, Instant)| now.saturating_duration_since(at) > ASK_AGAIN;
        if sitting.asked.is_none_or(waited) {
            sitting.asked = self.photograph(game, ped, now).or(sitting.asked);
        }
        Some(sitting)
    }

    /// The photograph asked for: its name, or none while the game is not ready for one.
    fn photograph(&mut self, game: &Game, ped: u128, now: Instant) -> Option<(u32, Instant)> {
        if !game.bool(native!("_STREAMING_PRESET_ARE_ASSETS_READY"), &[]) {
            return None;
        }
        let name = FIRST_NAME + self.named;
        let arguments: [Value; 3] = [json!(name), entity(ped), json!(VARIANT)];
        if !game.bool(native!("_STREAMING_PRESET_RENDER_CHARACTER"), &arguments) {
            return None;
        }
        self.named += 1;
        Some((name, now))
    }

    fn over(
        &mut self,
        game: &Game,
        sitting: Sitting,
        portrait: Option<Made>,
        now: Instant,
    ) -> Option<Sitting> {
        let look = sitting.sitter.look().clone();
        self.kept.insert(look, portrait);
        sitting.sitter.leave(game, now);
        None
    }

    /// How many portraits there are.
    pub(super) fn made(&self) -> usize {
        self.kept.values().flatten().count()
    }

    /// Whether nobody sits for one now.
    pub(super) fn idle(&self) -> bool {
        self.sitting.is_none()
    }

    /// Nobody sits any more; the portraits made stay.
    pub(super) fn clear(&mut self, game: &Game) {
        if let Some(sitting) = self.sitting.take() {
            sitting.sitter.leave(game, Instant::now());
        }
    }
}

/// The texture of the portrait `name`, once it is made.
fn texture(game: &Game, name: u32) -> Option<u64> {
    let key = game.int(
        native!("_STREAMING_PRESET_GET_CHARACTER_TEXTURE"),
        &[json!(name)],
    )?;
    (key != 0).then_some(key as u64)
}
