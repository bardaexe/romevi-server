// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portraits, made by the game itself: its own portrait system (`_STREAMING_PRESET_*`, which
//! photographs the story's characters for its screens) photographs a person with the entry's look,
//! made for it out of sight and taken away afterwards. What it gives is a head and shoulders with
//! nothing behind them. Each look is photographed once a run of the game; one person sits at a time.
//! Nothing leaves this PC.
//!
//! The game holds eight portraits and no more, so each one's pixels are taken from it
//! (`romevi_game::ui::portraits`) and kept in a picture of ours, which is what is shown. Its own eight
//! places are free again at once, for the story and for the next. Only where that cannot be done is the
//! game's picture shown, and then few looks have one ([`MOST_IN_PLACE`]).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use romevi_game::ui::portraits as copies;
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
/// How many people are made in a look and photographed while the pictures show nobody. The same person
/// asked again never came out better.
const MOST_EMPTY: u32 = 3;
/// How often a portrait the game lost is made again before its look keeps the outline.
const MOST_LOSSES: u32 = 2;
/// How long a look's portrait may take, from the order to its texture.
const PATIENCE: Duration = Duration::from_secs(60);
/// How long a copied portrait may take before it is ordered the game's own way.
const COPY_PATIENCE: Duration = Duration::from_secs(45);
/// The most portraits left in the game's own places: it has eight, and needs some itself.
const MOST_IN_PLACE: usize = 6;
/// The most portraits a run of the game keeps: each is a texture of the game's, kept until it ends. It
/// keeps a broken or hostile server from filling the graphics card.
const MOST: usize = 512;

/// A picture for a sprite: its key in the game's store and its texture's name.
pub(super) type Picture = (u64, u32);

/// A look's portrait in the game's store.
#[derive(Clone, Copy, Debug)]
struct Made {
    /// The name it was photographed under, and its texture's key.
    name: u32,
    picture: Picture,
    /// It is the game's own picture, not a copy.
    in_place: bool,
    /// How much of it is not seen through, in percent (0: not known).
    covered: usize,
}

/// A person having their portrait made.
struct Sitting {
    sitter: Sitter,
    since: Instant,
    /// When it was dressed.
    dressed: Option<Instant>,
    /// The name the photograph was asked for under, and when.
    asked: Option<(u32, Instant)>,
    /// How many pictures came that show nobody.
    empty: u32,
}

impl Sitting {
    /// How far it came, for the log.
    fn stands(&self) -> &'static str {
        match (self.dressed, self.asked) {
            _ if self.sitter.failed() => "the person could not be made",
            (None, _) => "the person was not dressed in time",
            _ if self.empty >= MOST_EMPTY => "the game's pictures of it show nobody",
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
    /// A portrait's pixels came, so copying works here.
    copied_once: bool,
}

impl Portraits {
    /// The portrait of `look`, once made.
    pub(super) fn of(&self, look: &Look) -> Option<Picture> {
        self.kept
            .get(look)
            .copied()
            .flatten()
            .map(|made| made.picture)
    }

    /// Before the portraits are drawn: one the game no longer has is not drawn, and is made again.
    pub(super) fn check(&mut self, game: &Game) {
        let losses = &mut self.losses;
        self.kept.retain(|look, portrait| {
            let Some(made) = portrait else {
                return true;
            };
            if !made.in_place {
                return true;
            }
            if let Some(key) = texture(game, made.name) {
                made.picture.0 = key;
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
        let in_place = self.kept.values().flatten().filter(|made| made.in_place);
        let room = self.kept.len() < MOST && (copies::copied() || in_place.count() < MOST_IN_PLACE);
        let Some(look) = next.filter(|_| room) else {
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
            empty: 0,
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
        if late || sitting.empty >= MOST_EMPTY || sitting.sitter.failed() {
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
        // Longer for the next one after a picture that shows nobody.
        if now.saturating_duration_since(dressed) < SETTLE * (1 + sitting.empty) {
            return Some(sitting);
        }
        let came = sitting
            .asked
            .and_then(|(name, _)| self.finished(game, name));
        if let Some(Err(why)) = &came {
            let look = sitting.sitter.look().clone();
            tracing::info!(
                "switcher: another person of model {:016X}: {why}",
                look.model
            );
            let another = Sitter::new(look);
            std::mem::replace(&mut sitting.sitter, another).leave(game, now);
            return Some(Sitting {
                sitter: sitting.sitter,
                since: now,
                dressed: None,
                asked: None,
                empty: sitting.empty + 1,
            });
        }
        if let Some(Ok(made)) = came {
            tracing::info!(
                "switcher: a portrait of model {:016X} in {} ms, {} % covered",
                sitting.sitter.look().model,
                now.saturating_duration_since(sitting.since).as_millis(),
                made.covered
            );
            return self.over(game, sitting, Some(made), now);
        }
        let asked_first = now.saturating_duration_since(dressed);
        if copies::copied() && !self.copied_once && asked_first > COPY_PATIENCE {
            tracing::warn!("switcher: the portraits cannot be copied, so only a few are made");
            copies::give_up_copies();
            sitting.asked = None;
            sitting.since = now;
        }
        let waited = |(_, at): (u32, Instant)| now.saturating_duration_since(at) > ASK_AGAIN;
        if sitting.asked.is_none_or(waited) {
            sitting.asked = self.photograph(game, ped, now).or(sitting.asked);
        }
        Some(sitting)
    }

    /// The portrait ordered as `name`, once it is there: a picture of ours with its pixels, or the game's.
    fn finished(&mut self, game: &Game, name: u32) -> Option<Result<Made, String>> {
        if !copies::copied() {
            let picture = (texture(game, name)?, TEXTURE);
            return Some(Ok(Made {
                name,
                picture,
                in_place: true,
                covered: 0,
            }));
        }
        let copy = match copies::take(name)? {
            Ok(copy) => copy,
            Err(why) => return Some(Err(why)),
        };
        // Its pixels came, so copying works here.
        self.copied_once = true;
        let own = format!("romevi_portrait_{name:x}");
        let (width, height) = (copy.width, copy.height);
        let put = romevi_game::phone::put_picture(game.image(), &own, width, height, &copy.pixels);
        Some(put.map(|picture| Made {
            name,
            picture,
            in_place: false,
            covered: copy.covered,
        }))
    }

    /// The photograph asked for: its name, or none while the game is not ready for one.
    fn photograph(&mut self, game: &Game, ped: u128, now: Instant) -> Option<(u32, Instant)> {
        if !game.bool(native!("_STREAMING_PRESET_ARE_ASSETS_READY"), &[]) {
            return None;
        }
        let name = copies::FIRST_NAME + self.named;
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
