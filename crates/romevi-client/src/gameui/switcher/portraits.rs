// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portraits, made by the game itself: its own portrait system (`_STREAMING_PRESET_*`, which
//! photographs the story's characters for its screens) photographs a person with the entry's look,
//! made for it out of sight and taken away afterwards. What it gives is a head and shoulders with
//! nothing behind them. Each look is photographed once a run of the game. The game photographs one person
//! after the other, about two seconds each, so a few are made and dressed ahead and wait in its queue
//! ([`MOST_SITTING`]). Nothing leaves this PC.
//!
//! The game holds eight portraits and no more, so each one's pixels are taken from it
//! (`romevi_game::ui::portraits`) and kept in a picture of ours, which is what is shown. Its own eight
//! places are free again at once, for the story and for the next. Only where that cannot be done is the
//! game's picture shown, and then few looks have one ([`MOST_IN_PLACE`]).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use romevi_game::ui::portraits::{self as copies, NoPortrait};
use romevi_session::Look;
use serde_json::{Value, json};

use crate::game::{Game, dress, entity, native};
use crate::world::look::Sitter;

/// The game's own preset for a character's portrait, and the texture's name in what it makes.
const PRESET: u32 = 0xE5D3_FEB6;
const TEXTURE: u32 = 0xA670_0457;
/// Which of the system's variants is asked for: 0 to 3 take equally long and differ in the pose.
const VARIANT: u32 = 1;
/// The people made ahead at once. The game queues eight orders, and needs some places itself; with four,
/// one was nearly always waiting there.
const MOST_SITTING: usize = 4;
/// How long a photograph may take, the others in the queue included, before it is asked for again. The
/// game tells when it gives one up, so this is only for an order that is lost.
const ASK_AGAIN: Duration = Duration::from_secs(30);
/// How many people are made in a look and photographed while the pictures show nobody. The same person
/// asked again never came out better.
const MOST_EMPTY: u32 = 3;
/// How often one person is asked for again after the game gave the order up: what they wear was still
/// loading. Then another person is made.
const MOST_GIVEN_UP: u32 = 2;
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
    /// What the person wore when it was asked for, and whether it was asked for again because a piece of
    /// the look came on afterwards.
    wore: Vec<u32>,
    again: bool,
    /// How often the game gave up on this person, and how many pictures came that show nobody.
    given_up: u32,
    empty: u32,
}

impl Sitting {
    /// A person in `look`, `empty` others having come out as nobody.
    fn new(look: Look, since: Instant, empty: u32) -> Self {
        Self {
            sitter: Sitter::new(look),
            since,
            dressed: None,
            asked: None,
            wore: Vec::new(),
            again: false,
            given_up: 0,
            empty,
        }
    }

    /// How far it came, for the log.
    fn stands(&self) -> &'static str {
        match (self.dressed, self.asked) {
            _ if self.sitter.failed() => "the person could not be made",
            _ if self.empty >= MOST_EMPTY => "the game's pictures of it show nobody",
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
    sitting: Vec<Sitting>,
    /// The names used up, and the portraits the game lost.
    named: u32,
    losses: u32,
    requested: bool,
    /// A portrait's pixels came, so copying works here.
    copied_once: bool,
    /// When the game last gave an order up: it answers, so copying is not to be given up yet.
    answered: Option<Instant>,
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

    /// One frame: the first of `wanted` without a portrait have theirs made, near `at`, a few at a time. A
    /// sitter whose look nobody wants any more goes.
    pub(super) fn step(&mut self, game: &Game, wanted: &[&Look], at: [f32; 3], now: Instant) {
        for sitting in std::mem::take(&mut self.sitting) {
            if !wanted.contains(&sitting.sitter.look()) {
                sitting.sitter.leave(game, now);
            } else if let Some(sitting) = self.sit(game, sitting, at, now) {
                self.sitting.push(sitting);
            }
        }
        // Pictures left in the game's own places stay there: those on their way count as well.
        let in_place = self.kept.values().flatten().filter(|made| made.in_place);
        let room = self.sitting.len() < MOST_SITTING
            && self.kept.len() + self.sitting.len() < MOST
            && (copies::copied() || in_place.count() + self.sitting.len() < MOST_IN_PLACE);
        let sits = |look: &Look| self.sitting.iter().any(|one| one.sitter.look() == look);
        let mut without = wanted
            .iter()
            .filter(|look| !self.kept.contains_key(**look) && !sits(look));
        let Some(look) = without.next().filter(|_| room) else {
            return;
        };
        if !std::mem::replace(&mut self.requested, true) {
            game.run(native!("_STREAMING_PRESET_REQUEST"), &[json!(PRESET)]);
        }
        self.sitting.push(Sitting::new((*look).clone(), now, 0));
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
            // Another person is being made: an order for the one before it is worth nothing.
            (sitting.dressed, sitting.asked) = (None, None);
            return Some(sitting);
        };
        let dressed = *sitting.dressed.get_or_insert(now);
        match sitting.asked.and_then(|(name, _)| finished(game, name)) {
            Some(Err(NoPortrait::GivenUp)) if sitting.given_up < MOST_GIVEN_UP => {
                sitting.given_up += 1;
                sitting.asked = None;
                self.answered = Some(now);
            }
            Some(Err(NoPortrait::GivenUp)) => {
                // No picture came, so none showed nobody; the time runs on.
                self.answered = Some(now);
                let (since, empty) = (sitting.since, sitting.empty);
                let another = another(game, sitting, "the game gave up on its portrait", now);
                return Some(Sitting {
                    since,
                    empty,
                    ..another
                });
            }
            Some(Err(NoPortrait::Useless(why))) => return Some(another(game, sitting, &why, now)),
            Some(Ok(came)) if !came.whole() && sitting.empty == 0 => {
                // Of a second person the same picture is taken: the look may be no human's.
                let why = "a portrait without a face or shoulders";
                return Some(another(game, sitting, why, now));
            }
            Some(Ok(_)) if !sitting.again && came_on_since(game, ped, &sitting) => {
                (sitting.again, sitting.asked) = (true, None);
            }
            Some(Ok(came)) => return self.came(game, sitting, came, now),
            None => {}
        }
        let silent_since = self.answered.map_or(dressed, |at| at.max(dressed));
        let silent = now.saturating_duration_since(silent_since);
        if copies::copied() && !self.copied_once && silent > COPY_PATIENCE {
            tracing::warn!("switcher: the portraits cannot be copied, so only a few are made");
            copies::give_up_copies();
            sitting.asked = None;
            sitting.since = now;
        }
        let waited = |(_, at): (u32, Instant)| now.saturating_duration_since(at) > ASK_AGAIN;
        if sitting.asked.is_none_or(waited)
            && let Some(asked) = self.photograph(game, ped, now)
        {
            sitting.asked = Some(asked);
            sitting.wore = worn(game, ped, sitting.sitter.look());
        }
        Some(sitting)
    }

    /// The portrait of `sitting` is there: a picture of ours is made of its pixels, or it is the game's.
    fn came(&mut self, game: &Game, sitting: Sitting, came: Came, now: Instant) -> Option<Sitting> {
        let made = match came {
            Came::InPlace(name, picture) => Made {
                name,
                picture,
                in_place: true,
                covered: 0,
            },
            Came::Copy(name, copy) => {
                // Its pixels came, so copying works here.
                self.copied_once = true;
                let own = format!("romevi_portrait_{name:x}");
                let (width, height, pixels) = (copy.width, copy.height, &copy.pixels);
                let put =
                    romevi_game::phone::put_picture(game.image(), &own, width, height, pixels);
                match put {
                    Ok(picture) => Made {
                        name,
                        picture,
                        in_place: false,
                        covered: copy.covered,
                    },
                    Err(why) => return Some(another(game, sitting, &why, now)),
                }
            }
        };
        let after = |at: Option<Instant>| {
            at.map_or(0, |at| {
                at.saturating_duration_since(sitting.since).as_millis()
            })
        };
        tracing::info!(
            "switcher: a portrait of model {:016X} in {} ms (dressed after {}, asked for after {}), {} % \
             covered",
            sitting.sitter.look().model,
            after(Some(now)),
            after(sitting.dressed),
            after(sitting.asked.map(|(_, at)| at)),
            made.covered
        );
        self.over(game, sitting, Some(made), now)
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
        self.sitting.is_empty()
    }

    /// Nobody sits any more; the portraits made stay.
    pub(super) fn clear(&mut self, game: &Game) {
        for sitting in self.sitting.drain(..) {
            sitting.sitter.leave(game, Instant::now());
        }
    }
}

/// A photograph that came: its name with the game's own picture, or with the pixels.
enum Came {
    InPlace(u32, Picture),
    Copy(u32, copies::Portrait),
}

impl Came {
    /// Whether it shows a whole person, as far as that is known.
    fn whole(&self) -> bool {
        match self {
            Self::InPlace(..) => true,
            Self::Copy(_, copy) => copy.whole,
        }
    }
}

/// The portrait ordered as `name`, once it is there, or why there is none.
fn finished(game: &Game, name: u32) -> Option<Result<Came, NoPortrait>> {
    if copies::copied() {
        return copies::take(name).map(|came| came.map(|copy| Came::Copy(name, copy)));
    }
    let picture = (texture(game, name)?, TEXTURE);
    Some(Ok(Came::InPlace(name, picture)))
}

/// Another person in the look of `sitting`, whose photograph is of no use.
fn another(game: &Game, sitting: Sitting, why: &str, now: Instant) -> Sitting {
    let look = sitting.sitter.look().clone();
    tracing::info!(
        "switcher: another person of model {:016X}: {why}",
        look.model
    );
    sitting.sitter.leave(game, now);
    Sitting::new(look, now, sitting.empty + 1)
}

/// The pieces of `look` that `ped` is drawn in.
fn worn(game: &Game, ped: u128, look: &Look) -> Vec<u32> {
    let drawn = dress::worn(game, ped).unwrap_or_default();
    let pieces = drawn.into_iter().map(|(piece, _)| piece);
    pieces.filter(|piece| look.pieces.contains(piece)).collect()
}

/// Whether a piece of the look came on after the photograph was asked for: it may not be in it.
fn came_on_since(game: &Game, ped: u128, sitting: &Sitting) -> bool {
    worn(game, ped, sitting.sitter.look())
        .iter()
        .any(|piece| !sitting.wore.contains(piece))
}

/// The texture of the portrait `name`, once it is made.
fn texture(game: &Game, name: u32) -> Option<u64> {
    let key = game.int(
        native!("_STREAMING_PRESET_GET_CHARACTER_TEXTURE"),
        &[json!(name)],
    )?;
    (key != 0).then_some(key as u64)
}
