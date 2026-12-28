// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What each game is sent of the interactions: a face is one thing of an interaction in one
//! player's game. With one option open to the player it is that option's own prompt; with several
//! (or a greyed one) the game is sent them all and shows them itself, with a button each. The same
//! packet has one prompt for them, all that a game that cannot do that reads: it opens the game's
//! list menu with them (`uses`). An interaction on many things has a face for each near the player.
//!
//! A game names a face by a number. The prompt of an interaction's first option on its own target
//! has the interaction's id; every other face a number of its own, so a press on what was shown a
//! moment ago is never taken for what is shown now.
use std::collections::BTreeMap;
use std::time::Instant;

use romevi_session::gameui::{self as wire, Support, Target};
use romevi_session::packet::ToClient;

use super::asking::AskKey;
use super::interactions::{Entry, Every, FIRST, On};
use super::registry::{PlayerUi, Registry};
use super::view::{Nearby, PlayerView, View, distance, target_position};
use super::{ASK_AHEAD, STREAM_RADIUS};

/// Of an interaction on many things, how many near a player their game is sent.
const NEAREST_OF_MANY: usize = 4;

/// How far a prompt that is shown all over an area reaches in the game, in metres: past any area.
/// The server says who is in the area.
const EVERYWHERE: f32 = 100_000.0;

/// Which of an interaction's things a face is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Whom {
    /// The one it was made on: a place, an entity, a player, an area, or a model's object.
    Own,
    /// One entity, or one player, of many.
    Entity(u32),
    Player(u64),
}

/// What a press on a face does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Press {
    Uses(u32),
    Lists,
}

/// Which face: of an interaction, on what, doing what.
pub(super) type FaceKey = (u32, Whom, Press);

/// One prompt a player's game has.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Face {
    pub(super) interaction: u32,
    pub(super) whom: Whom,
    pub(super) press: Press,
    /// The options it stands for, the greyed ones too.
    pub(super) options: Vec<u32>,
    /// Of the interaction when it was sent.
    pub(super) version: u64,
}

impl Face {
    fn key(&self) -> FaceKey {
        (self.interaction, self.whom, self.press)
    }

    /// The face as `player`'s game is given it.
    fn sent_to(&self, id: u32, entry: &Entry, player: u64) -> Option<wire::Interaction> {
        let spec = &entry.spec;
        let shown = || {
            self.options
                .iter()
                .filter_map(|key| spec.option(*key))
                .collect::<Vec<_>>()
        };
        let first = spec.option(*self.options.first()?)?;
        let (label, hold) = match self.press {
            Press::Uses(_) => (&first.label, first.hold),
            Press::Lists => (&spec.label, 0),
        };
        let own = self.own_label(entry, player);
        let area = matches!(spec.on, On::Area { .. });
        Some(wire::Interaction {
            id,
            target: target_of(&spec.on, self.whom)?,
            label: own.unwrap_or(label).clone(),
            hold,
            radius: if area {
                EVERYWHERE
            } else {
                shown().iter().fold(0.0, |most, o| most.max(o.radius))
            },
            facing: spec.facing && !area,
            on_foot: shown().iter().all(|option| option.on_foot),
        })
    }

    /// The words `player` alone has for it: for the prompt the interaction has when all of it is
    /// shown.
    fn own_label<'a>(&self, entry: &'a Entry, player: u64) -> Option<&'a String> {
        (self.press == Press::Lists || entry.spec.options.len() == 1)
            .then(|| entry.labels.get(&player))
            .flatten()
    }

    /// Its options, for a game that shows them itself; none for one that is a prompt of its own.
    fn offers(&self, id: u32, entry: &Entry, player: u64) -> Option<wire::Offers> {
        if self.press != Press::Lists {
            return None;
        }
        let spec = &entry.spec;
        let area = matches!(spec.on, On::Area { .. });
        let own = self.own_label(entry, player).cloned();
        // An interaction of one option is called what the option is: no title.
        let titled = spec.options.len() > 1;
        let options = self.options.iter().filter_map(|key| spec.option(*key));
        Some(wire::Offers {
            of: id,
            title: own
                .clone()
                .or_else(|| spec.titled.then(|| spec.label.clone()))
                .filter(|_| titled),
            options: options
                .map(|option| wire::Offer {
                    key: option.key,
                    label: own
                        .clone()
                        .filter(|_| !titled)
                        .unwrap_or_else(|| option.label.clone()),
                    description: option.description.clone(),
                    hold: option.hold,
                    radius: if area { EVERYWHERE } else { option.radius },
                    on_foot: option.on_foot,
                    greyed: !option.enabled,
                })
                .collect(),
        })
    }
}

/// What a game is to be told of its faces, in packets of at most [`wire::MAX_SENT_OPTIONS`]
/// options; the options of an interaction are in the packet it is in.
fn packets(
    changed: Vec<(wire::Interaction, Option<wire::Offers>)>,
    mut remove: Vec<u32>,
) -> Vec<ToClient> {
    let mut out = Vec::new();
    let (mut set, mut options, mut count) = (Vec::new(), Vec::new(), 0);
    for (item, offers) in changed {
        let more = offers.as_ref().map_or(0, |offers| offers.options.len());
        if count > 0 && count + more > wire::MAX_SENT_OPTIONS {
            out.push(ToClient::UiInteractions {
                set: std::mem::take(&mut set),
                remove: std::mem::take(&mut remove),
                options: std::mem::take(&mut options),
            });
            count = 0;
        }
        count += more;
        set.push(item);
        options.extend(offers);
    }
    if !set.is_empty() || !remove.is_empty() {
        out.push(ToClient::UiInteractions {
            set,
            remove,
            options,
        });
    }
    out
}

/// The target a game is given for `whom` of an interaction on `on`.
pub(super) fn target_of(on: &On, whom: Whom) -> Option<Target> {
    let offset = match on {
        On::One(target) if whom == Whom::Own => return Some(*target),
        On::Area { at } => return Some(Target::Position(*at)),
        On::One(Target::Model { offset, .. }) | On::Every { offset, .. } => *offset,
        On::One(_) => return None,
    };
    match whom {
        Whom::Entity(id) => Some(Target::Entity { id, offset }),
        Whom::Player(id) => Some(Target::Player { id, offset }),
        Whom::Own => None,
    }
}

/// One thing of an interaction near a player: what, and how far (none for a model's objects,
/// whose place only the game knows).
type Candidate = (Whom, Option<f32>);

/// What a step reads of the world once, for every player.
pub(super) struct Scene {
    /// Per interaction on one thing: where it is and its bucket.
    places: BTreeMap<u32, ([f32; 3], Option<u32>)>,
    players: Vec<(u64, PlayerView)>,
    /// How far around a player entities are looked at; none when no interaction needs it.
    look: Option<f32>,
}

impl Registry {
    pub(super) fn scene(&self, view: &dyn View) -> Scene {
        let mut scene = Scene {
            places: BTreeMap::new(),
            players: Vec::new(),
            look: None,
        };
        let mut on_players = false;
        for (id, entry) in &self.interactions {
            let bucket = match &entry.spec.on {
                On::One(Target::Entity { id, .. }) => view.entity(*id).map(|e| e.bucket),
                On::One(Target::Player { id, .. }) => view.player(*id).map(|p| p.bucket),
                on => {
                    on_players |= matches!(
                        on,
                        On::Every {
                            kind: Every::Player,
                            ..
                        }
                    );
                    if on.looks_at_entities() {
                        let far = entry.spec.reach() + ASK_AHEAD;
                        scene.look = Some(scene.look.map_or(far, |look| look.max(far)));
                    }
                    None
                }
            };
            if let Some(at) = self.position_of(view, *id) {
                scene.places.insert(*id, (at, bucket));
            }
        }
        if on_players {
            scene.players = view
                .players()
                .into_iter()
                .filter_map(|id| Some((id, view.player(id)?)))
                .collect();
        }
        scene
    }

    /// Send `player`'s game the faces near them, nearest first, and those on models (which it
    /// finds itself), oldest first; and take away the others. What has to be asked first is put
    /// down to be asked.
    pub(super) fn stream(
        &mut self,
        view: &dyn View,
        scene: &Scene,
        now: Instant,
        (player, seen): (u64, &PlayerView),
    ) {
        let support = self
            .players
            .get(&player)
            .map_or(Support::ALL, PlayerUi::support);
        let wanted = match seen.position {
            Some(position) if support.interactions => {
                self.wanted(view, scene, now, (player, seen, position), support.menu)
            }
            _ => Vec::new(),
        };
        let faces = self.numbered(player, wanted);
        let state = self.players.entry(player).or_default();
        let changed: Vec<_> = faces
            .iter()
            .filter(|(id, face)| state.faces.get(id) != Some(face))
            .filter_map(|(id, face)| {
                let entry = self.interactions.get(&face.interaction)?;
                let item = face.sent_to(*id, entry, player)?;
                Some((item, face.offers(*id, entry, player)))
            })
            .collect();
        let remove: Vec<u32> = state
            .faces
            .keys()
            .filter(|id| !faces.contains_key(id))
            .copied()
            .collect();
        state.faces = faces;
        for packet in packets(changed, remove) {
            self.send(player, packet);
        }
    }

    /// The faces `player`'s game should have now.
    fn wanted(
        &mut self,
        view: &dyn View,
        scene: &Scene,
        now: Instant,
        (player, seen, position): (u64, &PlayerView, [f32; 3]),
        lists: bool,
    ) -> Vec<Face> {
        let around = scene
            .look
            .map(|radius| view.near(position, radius, seen.bucket))
            .unwrap_or_default();
        let mut near: Vec<(f32, Face)> = Vec::new();
        let mut on_models: Vec<Face> = Vec::new();
        let mut asked: Vec<AskKey> = Vec::new();
        for (id, entry) in &self.interactions {
            if !entry.open_to(player, seen) {
                continue;
            }
            for (whom, far) in candidates(*id, entry, scene, &around, (player, seen, position)) {
                if far.is_some_and(|far| far > STREAM_RADIUS) {
                    continue;
                }
                let options =
                    self.open_options((*id, entry, whom), (player, seen), far, &mut asked);
                let Some(face) = face_of(*id, entry, whom, options, lists) else {
                    continue;
                };
                match far {
                    Some(far) => near.push((far, face)),
                    None => on_models.push(face),
                }
            }
        }
        self.ask_for(player, now, &asked);
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.truncate(wire::MAX_SENT_INTERACTIONS);
        on_models.truncate(wire::MAX_SENT_MODELS);
        near.into_iter()
            .map(|(_, face)| face)
            .chain(on_models)
            .collect()
    }

    /// Each face under its number: the one it had, or a new one.
    fn numbered(&mut self, player: u64, wanted: Vec<Face>) -> BTreeMap<u32, Face> {
        let had: BTreeMap<FaceKey, u32> = self
            .players
            .get(&player)
            .map_or_else(BTreeMap::new, |state| {
                state.faces.iter().map(|(id, f)| (f.key(), *id)).collect()
            });
        wanted
            .into_iter()
            .map(|face| {
                let id = if face.whom == Whom::Own && face.press == Press::Uses(FIRST) {
                    face.interaction
                } else {
                    had.get(&face.key())
                        .copied()
                        .unwrap_or_else(|| self.next_id())
                };
                (id, face)
            })
            .collect()
    }
}

/// The face for `options`, those open to a player: none without one.
fn face_of(id: u32, entry: &Entry, whom: Whom, mut options: Vec<u32>, lists: bool) -> Option<Face> {
    let usable = |key: &u32| entry.spec.option(*key).is_some_and(|option| option.enabled);
    // A game without the list shows the first that can be used.
    if !lists {
        options.retain(usable);
        options.truncate(1);
    }
    let press = match options.as_slice() {
        [] => return None,
        [only] if usable(only) => Press::Uses(*only),
        _ => Press::Lists,
    };
    Some(Face {
        interaction: id,
        whom,
        press,
        options,
        version: entry.version,
    })
}

/// The things of interaction `id` near `player`.
fn candidates(
    id: u32,
    entry: &Entry,
    scene: &Scene,
    around: &[Nearby],
    (player, seen, position): (u64, &PlayerView, [f32; 3]),
) -> Vec<Candidate> {
    let on = &entry.spec.on;
    match on {
        On::Area { .. } => {
            return Vec::from_iter(
                entry
                    .inside
                    .contains(&player)
                    .then_some((Whom::Own, Some(0.0))),
            );
        }
        On::One(Target::Player { id, .. }) if *id == player => return Vec::new(),
        On::One(target) if !matches!(target, Target::Model { .. }) => {
            return Vec::from_iter(scene.places.get(&id).and_then(|(at, bucket)| {
                (bucket.is_none_or(|bucket| bucket == seen.bucket))
                    .then(|| (Whom::Own, Some(distance(position, *at))))
            }));
        }
        _ => {}
    }
    let within = entry.spec.reach() + ASK_AHEAD;
    let mut many: Vec<(Whom, f32)> = Vec::new();
    if let On::Every {
        kind: Every::Player,
        offset,
    } = on
    {
        for (other, theirs) in &scene.players {
            if *other == player || theirs.bucket != seen.bucket {
                continue;
            }
            if let Some(at) = super::view::on_player(theirs, *offset) {
                many.push((Whom::Player(*other), distance(position, at)));
            }
        }
    } else {
        for entity in around {
            if let Some(offset) = on.each(entity) {
                let at = super::view::on_entity(&entity.seen, offset);
                many.push((Whom::Entity(entity.id), distance(position, at)));
            }
        }
    }
    many.retain(|(_, far)| *far <= within);
    many.sort_by(|a, b| a.1.total_cmp(&b.1));
    many.truncate(NEAREST_OF_MANY);
    let model = matches!(on, On::One(_)).then_some((Whom::Own, None));
    many.into_iter()
        .map(|(whom, far)| (whom, Some(far)))
        .chain(model)
        .collect()
}

/// Where `whom` of an interaction on `on` is now; none when it is gone, and for a model's object.
pub(super) fn place_of(view: &dyn View, on: &On, whom: Whom) -> Option<[f32; 3]> {
    target_position(view, &target_of(on, whom)?)
}
