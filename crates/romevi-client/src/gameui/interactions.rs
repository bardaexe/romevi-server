// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The interactions the server sent, made and taken away in the game as the player comes near
//! them and leaves, and their presses turned into reports, without the game: the game is a
//! [`Backend`].
//!
//! What is on one thing is shown together ([`Group`]), each option on a button of its own
//! ([`super::slots`]), the game's own way: on a person in the focus (the player holds the focus
//! button), on a thing or a place directly, and as button prompts where the player need not turn
//! to it ([`Style`]). An option is shown only while its player is within its radius (and on foot
//! when it asks), and stays a little further out. What changes while it is shown changes in place.
//!
//! A press is reported once, when the button has been down for the option's hold (at once for a
//! press); it is reported again only after the button went up. Every second the game is asked
//! whether it still has each group; one it lost is made again.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::gameui::{Interaction, Offer, Offers, Target};

use super::slots::{Had, Of, Use, arrange};

/// How much further than its radius a shown option stays, so it does not flicker.
pub(crate) const HYSTERESIS: f32 = 0.75;
/// How often a made group is checked.
pub(crate) const CHECK_EVERY: Duration = Duration::from_secs(1);
/// How far out of a vehicle's side its options stand, clear of its body.
const CLEAR_OF_THE_SIDE: f32 = 0.15;
/// How far an object of a model moves before its options are made again where it is now.
pub(crate) const MOVED: f32 = 0.1;
/// The words of the button that turns the page.
const MORE: &str = "More";

/// Where an interaction's target is in this game: where its prompt goes, the offset counted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Located {
    pub position: [f32; 3],
    /// This game's entity for an entity or player target.
    pub entity: Option<u128>,
}

/// What a group is made on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spot {
    pub at: Located,
    /// In the entity's frame.
    pub offset: [f32; 3],
}

/// How the game shows a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    /// One option on a thing or a place: the game's plain interaction.
    Alone,
    /// Several on a thing or a place, each on its button.
    Things,
    /// On a person: shown while the player holds the focus button on them.
    Focus,
    /// Button prompts, shown wherever the player looks.
    Buttons,
}

impl Style {
    /// How many buttons the game has for it.
    pub(crate) fn buttons(self) -> usize {
        match self {
            Style::Alone => 1,
            Style::Things => 3,
            Style::Focus | Style::Buttons => 4,
        }
    }
}

/// What the game holds for a group.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Group {
    pub style: Style,
    pub spot: Spot,
    /// The game's number for it, for a style that has one.
    pub id: i32,
}

/// What the game holds for one button of a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handle {
    /// The game's interaction manager: the id of an interaction or of an option in a group.
    Interaction(i32),
    /// A button prompt the framework shows: its handle.
    Prompt(i32),
}

/// What a button says and asks for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line {
    pub words: String,
    /// 0 for a press, else how long it is held, in ms.
    pub hold: u32,
    pub radius: f32,
    /// Shown, but the game does not let the player press it.
    pub greyed: bool,
}

/// The game, as interactions need it.
pub(crate) trait Backend {
    /// Where a target is now; none when this game does not have it. Of a model's objects, the
    /// one whose prompt is nearest the player.
    fn locate(&mut self, target: &Target) -> Option<Located>;
    /// Whether the player can focus on `entity`: a living person not in a vehicle.
    fn person(&mut self, entity: u128) -> bool;
    /// For a vehicle: its box (the low and the high corner) and the player's place, both in its frame.
    fn beside(&mut self, entity: u128) -> Option<([[f32; 3]; 2], [f32; 3])>;
    fn open(&mut self, style: Style, spot: &Spot) -> Option<Group>;
    /// Make button `button` of `group`.
    fn button(&mut self, group: &Group, button: usize, line: &Line) -> Option<Handle>;
    /// Give a made button another line; false when it has to be made again (a button prompt).
    fn change(&mut self, handle: Handle, line: &Line) -> bool;
    /// Show a made button no more; false when it is gone with that.
    fn hide(&mut self, handle: Handle) -> bool;
    /// Name the whole group; false when it cannot be done now.
    fn title(&mut self, group: &Group, title: &str) -> bool;
    fn close(&mut self, group: &Group, buttons: &[Handle]);
    /// Whether the game still has it.
    fn alive(&mut self, group: &Group, buttons: &[Handle]) -> bool;
    /// Whether a button is down now, for the hold it asks when the game keeps that itself.
    fn down(&mut self, handle: Handle) -> bool;
}

/// The player, as interactions need them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Near {
    pub position: Option<[f32; 3]>,
    pub in_vehicle: bool,
}

/// A use to report: the interaction, for one on a model which object it was, and which option of
/// several.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Used {
    pub id: u32,
    pub at: Option<[f32; 3]>,
    pub option: Option<u32>,
}

/// What is shown together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    /// Every button prompt: they share the screen.
    Screen,
    Person(u128),
    /// An entity, or 0 for a place, and where (as bits).
    Thing(u128, [u32; 3]),
    /// The nearest object of a model, and the offset (as bits).
    Model(u64, [u32; 3]),
}

/// An option the player is near.
struct Offered {
    of: Of,
    line: Line,
    /// For one on a model, where its object is.
    at: Option<[f32; 3]>,
}

/// What a group should show now.
struct Wanted {
    spot: Spot,
    title: Option<String>,
    offered: Vec<Offered>,
}

/// One button of a group.
#[derive(Default)]
struct Button {
    handle: Option<Handle>,
    shown: Option<(Use, Line)>,
    /// The last hold the game was given for it.
    hold: u32,
    at: Option<[f32; 3]>,
    down_since: Option<Instant>,
    /// Its press was reported, or it was down for something else: it has to go up first.
    reported: bool,
}

struct Made {
    group: Group,
    buttons: Vec<Button>,
    page: usize,
    title: Option<String>,
    checked: Instant,
}

/// The interactions of one session.
#[derive(Default)]
pub(crate) struct Interactions {
    wanted: BTreeMap<u32, (Interaction, Option<Offers>)>,
    made: BTreeMap<Key, Made>,
    /// The options near enough to be shown at the last step.
    near: BTreeSet<Of>,
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let difference = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (difference[0] * difference[0] + difference[1] * difference[1] + difference[2] * difference[2])
        .sqrt()
}

/// The middle of the side of `body` (the low and the high corner) that `player` stands at: in the middle of
/// a vehicle its options would be behind its own body, where the game shows none.
pub(super) fn side([low, high]: [[f32; 3]; 2], player: [f32; 3]) -> [f32; 3] {
    let middle = |axis: usize| (low[axis] + high[axis]) / 2.0;
    let half = |axis: usize| ((high[axis] - low[axis]) / 2.0).max(f32::EPSILON);
    let out = |axis: usize| (player[axis] - middle(axis)) / half(axis);
    let axis = usize::from(out(0).abs() < out(1).abs());
    let mut place = [middle(0), middle(1), middle(2)];
    place[axis] += (half(axis) + CLEAR_OF_THE_SIDE).copysign(out(axis));
    place
}

fn bits(place: [f32; 3]) -> [u32; 3] {
    place.map(f32::to_bits)
}

/// The options of `item`: those the server sent, or the one it is itself.
fn options(item: &Interaction, offers: Option<&Offers>) -> Vec<(Option<u32>, Offer)> {
    match offers {
        Some(offers) => {
            let options = offers.options.iter().cloned();
            options.map(|offer| (Some(offer.key), offer)).collect()
        }
        None => vec![(
            None,
            Offer {
                key: 0,
                label: item.label.clone(),
                description: String::new(),
                hold: item.hold,
                radius: item.radius,
                on_foot: item.on_foot,
                greyed: false,
            },
        )],
    }
}

fn line(offer: Offer) -> Line {
    let words = if offer.greyed && !offer.description.is_empty() {
        format!("{} ({})", offer.label, offer.description)
    } else {
        offer.label
    };
    Line {
        words,
        hold: offer.hold,
        radius: offer.radius,
        greyed: offer.greyed,
    }
}

/// Whether the player is within `offer`'s reach of where it is; one `shown` already stays a
/// little farther.
fn in_reach(offer: &Offer, at: [f32; 3], near: Near, shown: bool) -> bool {
    let slack = if shown { HYSTERESIS } else { 0.0 };
    near.position
        .is_some_and(|position| distance(at, position) <= offer.radius + slack)
        && !(offer.on_foot && near.in_vehicle)
}

impl Button {
    /// Whether its press is to be reported now: held long enough, once a hold.
    fn pressed(&mut self, game: &mut dyn Backend, now: Instant) -> bool {
        let (Some(handle), Some((_, line))) = (self.handle, &self.shown) else {
            return false;
        };
        if !game.down(handle) {
            self.down_since = None;
            self.reported = false;
            return false;
        }
        let since = *self.down_since.get_or_insert(now);
        // The interaction manager keeps the hold itself (its hold timing); a button prompt's is
        // measured here.
        let hold = match handle {
            Handle::Prompt(_) => Duration::from_millis(u64::from(line.hold)),
            Handle::Interaction(_) => Duration::ZERO,
        };
        if line.greyed || self.reported || now.saturating_duration_since(since) < hold {
            return false;
        }
        self.reported = true;
        true
    }

    /// Show `next` on it, as button `index` of `group`.
    fn show(
        &mut self,
        game: &mut dyn Backend,
        (group, index): (&Group, usize),
        next: Option<(Use, Line)>,
    ) {
        if self.handle.is_some() && self.shown == next {
            return;
        }
        // The same option, called or numbered otherwise, may be held through the change.
        let same = matches!((&self.shown, &next), (Some((a, x)), Some((b, y)))
            if a == b || x.words == y.words);
        match (&next, self.handle) {
            (Some((_, line)), Some(handle)) if !game.change(handle, line) => {
                if !game.hide(handle) {
                    self.handle = game.button(group, index, line);
                }
            }
            (Some((_, line)), None) => self.handle = game.button(group, index, line),
            (None, Some(handle)) if !game.hide(handle) => self.handle = None,
            _ => {}
        }
        if let Some((_, line)) = &next {
            self.hold = line.hold;
        }
        if !same {
            self.reported = true;
            self.down_since = None;
        }
        self.shown = next;
    }
}

impl Made {
    fn handles(&self) -> Vec<Handle> {
        self.buttons.iter().filter_map(|b| b.handle).collect()
    }

    /// Whether it has to be made anew to show `wanted` as `style`, each button for `uses`.
    fn stale(
        &mut self,
        game: &mut dyn Backend,
        (key, wanted): (Key, &Wanted),
        style: Style,
        now: Instant,
    ) -> bool {
        let moved = matches!(key, Key::Model(..))
            && distance(self.group.spot.at.position, wanted.spot.at.position) > MOVED;
        if self.group.style != style || moved || (self.title.is_some() && wanted.title.is_none()) {
            return true;
        }
        if now.saturating_duration_since(self.checked) < CHECK_EVERY {
            return false;
        }
        self.checked = now;
        let handles = self.handles();
        // The player went round to another side of a vehicle.
        self.group.spot.offset != wanted.spot.offset || !game.alive(&self.group, &handles)
    }

    /// What each button is for now.
    fn arranged(&mut self, wanted: &Wanted) -> Vec<Option<(Use, Line)>> {
        let had: Vec<Had<'_>> = self
            .buttons
            .iter()
            .map(|button| {
                let (shown, line) = button.shown.as_ref()?;
                Some((*shown, line.words.as_str()))
            })
            .collect();
        let offers: Vec<(Of, &str)> = wanted
            .offered
            .iter()
            .map(|offered| (offered.of, offered.line.words.as_str()))
            .collect();
        let buttons = self.group.style.buttons();
        let uses = arrange(buttons, &had, &offers, &mut self.page);
        uses.into_iter()
            .map(|button| {
                let line = match button? {
                    Use::Option(of) => wanted.offered.iter().find(|o| o.of == of)?.line.clone(),
                    Use::More => Line {
                        words: MORE.to_owned(),
                        hold: 0,
                        radius: wanted.offered.iter().fold(0.0, |r, o| r.max(o.line.radius)),
                        greyed: false,
                    },
                };
                button.map(|button| (button, line))
            })
            .collect()
    }

    /// Show `wanted`; false when the game has to make the group anew for it: it takes no hold
    /// back from a button it was given for.
    fn show(&mut self, game: &mut dyn Backend, wanted: &Wanted) -> bool {
        let next = self.arranged(wanted);
        let holds = matches!(
            self.group.style,
            Style::Alone | Style::Things | Style::Focus
        );
        let unheld = |(button, next): (&Button, &Option<(Use, Line)>)| {
            let presses = next.as_ref().is_some_and(|(_, line)| line.hold == 0);
            button.handle.is_some() && button.hold != 0 && presses
        };
        if holds && self.buttons.iter().zip(&next).any(unheld) {
            return false;
        }
        for (index, (button, next)) in self.buttons.iter_mut().zip(next).enumerate() {
            button.at = next.as_ref().and_then(|(shown, _)| {
                let offered = wanted.offered.iter();
                offered
                    .filter(|offered| Use::Option(offered.of) == *shown)
                    .find_map(|offered| offered.at)
            });
            button.show(game, (&self.group, index), next);
        }
        if self.title != wanted.title
            && let Some(title) = &wanted.title
            && game.title(&self.group, title)
        {
            self.title = wanted.title.clone();
        }
        true
    }

    /// The uses this frame's presses are; a press on "More" turns the page.
    fn used(&mut self, game: &mut dyn Backend, now: Instant, used: &mut Vec<Used>) {
        for button in &mut self.buttons {
            if !button.pressed(game, now) {
                continue;
            }
            match button.shown {
                Some((Use::Option((id, option)), _)) => used.push(Used {
                    id,
                    at: button.at,
                    option,
                }),
                Some((Use::More, _)) => self.page += 1,
                None => {}
            }
        }
    }
}

impl Interactions {
    /// What the server sent: these to add or change, with the options of those that have
    /// several, and those to take away.
    pub(crate) fn receive(
        &mut self,
        set: Vec<Interaction>,
        remove: &[u32],
        mut options: Vec<Offers>,
    ) {
        for id in remove {
            self.wanted.remove(id);
        }
        for item in set {
            let of = options.iter().position(|offers| offers.of == item.id);
            let offers = of.map(|at| options.swap_remove(at));
            self.wanted.insert(item.id, (item, offers));
        }
    }

    /// How many groups are made in the game now.
    #[cfg(test)]
    pub(crate) fn made(&self) -> usize {
        self.made.len()
    }

    /// Whether an interaction on a model is among them: the game's objects are looked at then.
    pub(crate) fn on_models(&self) -> bool {
        self.wanted
            .values()
            .any(|(item, _)| matches!(item.target, Target::Model { .. }))
    }

    /// One frame: make and take away, read the buttons. The uses, to report. `prompts`:
    /// every interaction at a place is a button prompt (the developer switch).
    pub(crate) fn step(
        &mut self,
        game: &mut dyn Backend,
        near: Near,
        now: Instant,
        prompts: bool,
    ) -> Vec<Used> {
        let wanted = self.gather(game, near, prompts);
        let gone: Vec<Key> = self
            .made
            .keys()
            .filter(|key| !wanted.contains_key(key))
            .copied()
            .collect();
        for key in gone {
            if let Some(made) = self.made.remove(&key) {
                game.close(&made.group, &made.handles());
            }
        }
        let mut used = Vec::new();
        for (key, wanted) in wanted {
            if let Some(made) = self.shown(game, (key, &wanted), now) {
                made.used(game, now, &mut used);
            }
        }
        used
    }

    /// What is near the player, by what is shown together.
    fn gather(
        &mut self,
        game: &mut dyn Backend,
        near: Near,
        prompts: bool,
    ) -> BTreeMap<Key, Wanted> {
        let mut groups: BTreeMap<Key, Wanted> = BTreeMap::new();
        let mut shown_now = BTreeSet::new();
        for (id, (item, offers)) in &self.wanted {
            let Some(at) = game.locate(&item.target) else {
                continue;
            };
            let offset = match item.target {
                Target::Position(_) => [0.0; 3],
                Target::Entity { offset, .. }
                | Target::Player { offset, .. }
                | Target::Model { offset, .. } => offset,
            };
            let model = matches!(item.target, Target::Model { .. }).then_some(at.position);
            let offered: Vec<Offered> = options(item, offers.as_ref())
                .into_iter()
                .filter(|(key, offer)| {
                    let shown = self.near.contains(&(*id, *key));
                    in_reach(offer, at.position, near, shown)
                })
                .map(|(key, offer)| Offered {
                    of: (*id, key),
                    line: line(offer),
                    at: model,
                })
                .collect();
            if offered.is_empty() {
                continue;
            }
            shown_now.extend(offered.iter().map(|offered| offered.of));
            let screen = !item.facing || (prompts && matches!(item.target, Target::Position(_)));
            let key = match (item.target, at.entity) {
                _ if screen => Key::Screen,
                (Target::Model { model, .. }, _) => Key::Model(model, bits(offset)),
                (_, Some(entity)) if game.person(entity) => Key::Person(entity),
                (_, Some(entity)) => Key::Thing(entity, bits(offset)),
                (_, None) => Key::Thing(0, bits(at.position)),
            };
            let title = offers.as_ref().and_then(|offers| offers.title.clone());
            let group = groups.entry(key).or_insert_with(|| {
                let on_its_middle = matches!(key, Key::Thing(..)) && offset == [0.0; 3];
                let beside = at.entity.filter(|_| on_its_middle);
                let beside = beside.and_then(|entity| game.beside(entity));
                Wanted {
                    spot: Spot {
                        at,
                        offset: beside.map_or(offset, |(body, player)| side(body, player)),
                    },
                    title: None,
                    offered: Vec::new(),
                }
            });
            group.title = group.title.take().or(title);
            group.offered.extend(offered);
        }
        self.near = shown_now;
        groups
    }

    /// `key`'s group, made when it is not and showing what is `wanted`; none when the game made
    /// none.
    fn shown(
        &mut self,
        game: &mut dyn Backend,
        (key, wanted): (Key, &Wanted),
        now: Instant,
    ) -> Option<&mut Made> {
        let made = self.made.remove(&key);
        let style = match key {
            Key::Screen => Style::Buttons,
            Key::Person(_) => Style::Focus,
            Key::Thing(..) | Key::Model(..) => {
                // One that had several stays as it is made: its buttons do not move.
                let several = made
                    .as_ref()
                    .is_some_and(|made| made.group.style == Style::Things);
                match wanted.offered.as_slice() {
                    [only] if !only.line.greyed && !several => Style::Alone,
                    _ => Style::Things,
                }
            }
        };
        let mut made = match made {
            Some(mut made) => {
                if made.stale(game, (key, wanted), style, now) {
                    game.close(&made.group, &made.handles());
                    made = open(game, style, wanted, Some(made), now)?;
                }
                made
            }
            None => open(game, style, wanted, None, now)?,
        };
        if !made.show(game, wanted) {
            game.close(&made.group, &made.handles());
            made = open(game, style, wanted, Some(made), now)?;
            made.show(game, wanted);
        }
        Some(self.made.entry(key).or_insert(made))
    }

    /// Take everything away (the session ended, or the game cannot show them).
    pub(crate) fn clear(&mut self, game: &mut dyn Backend) {
        for (_, made) in std::mem::take(&mut self.made) {
            game.close(&made.group, &made.handles());
        }
        self.wanted.clear();
        self.near.clear();
    }
}

/// A new group for `wanted`; its options go on the buttons they had in `before`.
fn open(
    game: &mut dyn Backend,
    style: Style,
    wanted: &Wanted,
    before: Option<Made>,
    now: Instant,
) -> Option<Made> {
    let group = game.open(style, &wanted.spot)?;
    let page = before.as_ref().map_or(0, |made| made.page);
    let mut had = before
        .map_or_else(Vec::new, |made| made.buttons)
        .into_iter();
    let buttons = (0..style.buttons())
        .map(|_| Button {
            handle: None,
            hold: 0,
            ..had.next().unwrap_or_default()
        })
        .collect();
    Some(Made {
        group,
        buttons,
        page,
        title: None,
        checked: now,
    })
}

#[cfg(test)]
#[path = "interactions_tests.rs"]
mod tests;
