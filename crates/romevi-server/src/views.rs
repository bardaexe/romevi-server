// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What each player is sent of the others (protocol 15): the players and shared entities near
//! them, as packed binary deltas against the last view their game confirmed.
//!
//! Interest: a player is listed for a viewer once within [`ENTER_RADIUS`], and stays listed until
//! farther than [`LEAVE_RADIUS`], so a player at the edge does not appear and vanish with every
//! step. Pair by pair: with 8 players that is at most 56 distances a turn; a grid of cells
//! replaces it when the player limit grows. Entities have their own radii
//! ([`ENTITY_ENTER_RADIUS`], [`ENTITY_LEAVE_RADIUS`]) and are found through the registry's grid;
//! a viewer always hears of what its game simulates and where its player sits. Each kind has its
//! own radii ([`radii`]): a prop is not worth sending from as far as a vehicle.
//!
//! Entities share a view's room: after the players, a view takes the entities that changed until
//! it would outgrow one datagram ([`datagram::CHUNK`]), those the viewer drives or simulates
//! first, then the nearest, each the nearer the longer it waited, so none waits for ever. Each
//! kind has a budget, a share of the room ([`budget`]) it fills first, so a crowd of props does
//! not hold vehicles back; room a kind leaves goes to the others. What did not fit goes in the
//! next views. An entity at rest is not sent at all, and the motion of one the viewer simulates
//! is not sent back to it.
//!
//! The world's lock is held only to take what a view may carry ([`candidates`]: the entities in
//! reach, packed, and the players' poses); the view is chosen and encoded after it is let go,
//! under the viewer's own lock, so the games' views are made side by side.

use std::collections::{BTreeMap, BTreeSet};

use romevi_session::{
    Error, PlayerId, Transform, datagram,
    entity::{EntityId, Kind, PackedEntity},
    state::{Baselines, MAX_VIEW, Packed, Seen, Sync, View, entity_entry_size},
};

use crate::entities::{Registry, distance as between};

/// A player this near a viewer enters their view.
pub(crate) const ENTER_RADIUS: f32 = 250.0;
/// A player in view leaves it when farther than this.
pub(crate) const LEAVE_RADIUS: f32 = 275.0;
/// An entity this near a viewer enters their view, and leaves it beyond the second.
pub(crate) const ENTITY_ENTER_RADIUS: f32 = 250.0;
pub(crate) const ENTITY_LEAVE_RADIUS: f32 = 275.0;
/// The room a view's entities have at least, however many players it lists.
pub(crate) const MIN_ENTITY_ROOM: usize = 192;

/// The radii an entity of `kind` enters a view within and leaves it beyond.
pub(crate) const fn radii(kind: Kind) -> (f32, f32) {
    match kind {
        Kind::Vehicle => (ENTITY_ENTER_RADIUS, ENTITY_LEAVE_RADIUS),
        Kind::Ped => (200.0, 225.0),
        Kind::Object => (150.0, 175.0),
    }
}

/// The share of a view's entity room, in percent, a kind fills before the others' leftovers.
pub(crate) const fn budget(kind: Kind) -> usize {
    match kind {
        Kind::Vehicle => 40,
        Kind::Ped => 35,
        Kind::Object => 25,
    }
}

/// An entity a view may carry, as the registry had it under the world's lock.
pub(crate) struct Candidate {
    id: EntityId,
    state: PackedEntity,
    kind: Kind,
    /// From the viewer.
    distance: f32,
    /// The viewer's game simulates it or the viewer sits in it: in the view wherever it is.
    mine: bool,
    simulating: bool,
    seated: bool,
}

/// What a view of `me` at `at` may carry of the registry: what `me`'s game simulates and where
/// `me` sits, then every entity within [`ENTITY_LEAVE_RADIUS`] (the view keeps those within its
/// radii); only those of `me`'s routing bucket (`crate::buckets`). Taken under the world's lock;
/// the view is made from it after.
pub(crate) fn candidates(
    me: PlayerId,
    at: Option<Transform>,
    registry: &Registry,
) -> Vec<Candidate> {
    let Some(at) = at.map(Transform::position) else {
        return Vec::new();
    };
    let bucket = registry.routing.bucket_of(me);
    let mine: BTreeSet<EntityId> = registry
        .simulated_by(me)
        .into_iter()
        .chain(registry.seat_of(me).map(|(id, _)| id))
        .filter(|id| registry.get(*id).is_some_and(|e| e.bucket == bucket))
        .collect();
    let near = registry
        .near(at, ENTITY_LEAVE_RADIUS)
        .filter(|entity| entity.bucket == bucket && !mine.contains(&entity.id))
        .filter(|entity| {
            let distance = between(at, entity.position());
            distance <= radii(entity.kind).1
        });
    mine.iter()
        .filter_map(|id| registry.get(*id))
        .chain(near)
        .map(|entity| Candidate {
            id: entity.id,
            state: entity.packed(),
            kind: entity.kind,
            distance: between(at, entity.position()),
            mine: mine.contains(&entity.id),
            simulating: entity.simulator == Some(me),
            seated: entity.seats.values().any(|p| *p == me),
        })
        .collect()
}

/// One viewer's side of the deltas.
#[derive(Default)]
pub(crate) struct Viewer {
    /// The number of the last view made for this viewer.
    number: u32,
    /// What the game knew after each recent view, by number: the baselines of the next deltas.
    sent: Baselines<Seen>,
    /// The viewer's game's own recent samples, by number: the baselines of its deltas.
    samples: Baselines<Option<Packed>>,
    /// The last sample of the game's that was decoded.
    acked: u32,
    /// Who is in view now.
    shown: BTreeSet<PlayerId>,
    /// The entities in range now (sent or waiting for room).
    entities: BTreeSet<EntityId>,
    /// How many views each changed entity waited for room.
    waited: BTreeMap<EntityId, u32>,
}

impl Viewer {
    /// Read the game's sync, keeping its sample as a baseline.
    pub(crate) fn read(&mut self, bytes: &[u8]) -> Result<Sync, Error> {
        let sync = Sync::decode(bytes, |number| self.samples.get(number).flatten())?;
        self.samples.keep(sync.sequence, sync.sample);
        self.acked = sync.sequence;
        Ok(sync)
    }

    /// The view to send to `me`: `others` and the `registry`'s entities near `at` (the
    /// viewer's pose; none sees nothing), as a delta against the view the game last confirmed
    /// (`ack`).
    #[cfg(test)]
    pub(crate) fn view(
        &mut self,
        me: PlayerId,
        at: Option<Transform>,
        (others, registry): (&[(PlayerId, Option<Transform>)], &Registry),
        header: Header,
        ack: u32,
    ) -> Vec<u8> {
        let candidates = candidates(me, at, registry);
        self.view_of(at, (others, &candidates), header, ack)
    }

    /// [`Viewer::view`] from what [`candidates`] took of the registry: made after the world's
    /// lock is let go.
    pub(crate) fn view_of(
        &mut self,
        at: Option<Transform>,
        (others, candidates): (&[(PlayerId, Option<Transform>)], &[Candidate]),
        header: Header,
        ack: u32,
    ) -> Vec<u8> {
        let mut listed: Vec<(f32, PlayerId, Option<Transform>)> = Vec::new();
        for (id, pose) in others {
            let Some(distance) = at.zip(*pose).map(|(at, pose)| distance(at, pose)) else {
                continue;
            };
            if distance <= ENTER_RADIUS || self.shown.contains(id) && distance <= LEAVE_RADIUS {
                listed.push((distance, *id, *pose));
            }
        }
        // Nearest first: if a view ever outgrows a datagram, the near players are its first part.
        // A view lists at most `MAX_VIEW` (the wire's limit): the nearest. What it lists is
        // what the game will know, so the rest are not listed at all (nor packed).
        if listed.len() > MAX_VIEW {
            listed.select_nth_unstable_by(MAX_VIEW, |a, b| a.0.total_cmp(&b.0));
            listed.truncate(MAX_VIEW);
        }
        listed.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.shown = listed.iter().map(|(_, id, _)| *id).collect();
        self.number = self.number.wrapping_add(1).max(1);
        let base = (ack != 0).then(|| self.sent.get(ack)).flatten();
        let mut view = View {
            number: self.number,
            time: header.time,
            base: ack,
            ack: self.acked,
            revision: header.revision,
            epoch: header.epoch,
            players: listed
                .into_iter()
                .map(|(_, id, pose)| (id, pose.map(Packed::pack)))
                .collect(),
            entities: Vec::new(),
        };
        let room = datagram::CHUNK
            .saturating_sub(view.encode(base.as_ref()).len())
            .max(MIN_ENTITY_ROOM);
        view.entities = self.entities(at, candidates, base.as_ref(), room);
        self.sent.keep(view.number, view.seen(base.as_ref()));
        view.encode(base.as_ref())
    }

    /// The entity entries of the next view: the ones to forget, then as many changed ones as
    /// `room` holds, most pressing first.
    fn entities(
        &mut self,
        at: Option<Transform>,
        candidates: &[Candidate],
        base: Option<&Seen>,
        room: usize,
    ) -> Vec<(EntityId, Option<romevi_session::entity::PackedEntity>)> {
        let mut in_range = BTreeSet::new();
        // (urgent, distance, id, state)
        let mut changed = Vec::new();
        if at.is_some() {
            let taken = candidates.iter().filter(|candidate| {
                let (enter, leave) = radii(candidate.kind);
                candidate.mine
                    || candidate.distance <= enter
                    || self.entities.contains(&candidate.id) && candidate.distance <= leave
            });
            for candidate in taken {
                let id = candidate.id;
                if !in_range.insert(id) {
                    continue;
                }
                let known = base.and_then(|base| base.entities.get(&id));
                let mut state = candidate.state.clone();
                let simulating = candidate.simulating;
                // Its own game has the motion of what it simulates: unless the generation
                // changed (the server's state wins), it is not sent back.
                if simulating
                    && let Some(known) = known.filter(|k| k.generation == state.generation)
                {
                    state.body = known.body;
                }
                let size = entity_entry_size(id, Some(&state), known);
                if size == 0 {
                    self.waited.remove(&id);
                    continue;
                }
                let urgent = simulating || candidate.seated;
                changed.push((urgent, candidate.distance, id, state, candidate.kind, size));
            }
        }
        let mut entries: Vec<_> = base
            .map(|base| {
                base.entities
                    .keys()
                    .filter(|id| !in_range.contains(id))
                    .map(|id| (*id, None))
                    .collect()
            })
            .unwrap_or_default();
        let mut room = room.saturating_sub(
            entries
                .iter()
                .map(|(id, _)| entity_entry_size(*id, None, None))
                .sum::<usize>(),
        );
        let waited = &self.waited;
        let priority = |(urgent, distance, id, ..): &(bool, f32, EntityId, _, Kind, usize)| {
            let waited = waited.get(id).copied().unwrap_or(0) as f32;
            (!urgent, distance / (1.0 + waited))
        };
        changed.sort_by(|a, b| {
            let (a, b) = (priority(a), priority(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        // First each kind within its budget (what the viewer simulates or sits in within none),
        // then whatever is left in the order of priority.
        let total = room;
        let mut spent: BTreeMap<Kind, usize> = BTreeMap::new();
        let mut later = Vec::new();
        for (urgent, _, id, state, kind, size) in changed {
            let used = spent.entry(kind).or_default();
            if size <= room && (urgent || *used + size <= total * budget(kind) / 100) {
                room -= size;
                *used += size;
                self.waited.remove(&id);
                entries.push((id, Some(state)));
            } else {
                later.push((id, state, size));
            }
        }
        let mut deferred = Vec::new();
        for (id, state, size) in later {
            if size <= room {
                room -= size;
                self.waited.remove(&id);
                entries.push((id, Some(state)));
            } else {
                deferred.push(id);
            }
        }
        for id in deferred {
            *self.waited.entry(id).or_default() += 1;
        }
        self.waited.retain(|id, _| in_range.contains(id));
        self.entities = in_range;
        entries
    }

    /// Who this viewer is sent now.
    pub(crate) fn shown(&self) -> &BTreeSet<PlayerId> {
        &self.shown
    }

    /// The entities in this viewer's range now.
    pub(crate) fn entities_in_range(&self) -> &BTreeSet<EntityId> {
        &self.entities
    }
}

/// What every view carries beside the players.
#[derive(Clone, Copy)]
pub(crate) struct Header {
    /// The server's clock in milliseconds.
    pub time: u32,
    pub revision: u64,
    pub epoch: u64,
}

fn distance(a: Transform, b: Transform) -> f32 {
    let [x, y, z] = a.position();
    let [bx, by, bz] = b.position();
    ((x - bx).powi(2) + (y - by).powi(2) + (z - bz).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::entity::{Body, Kind};

    use crate::entities::Origin;

    const ME: PlayerId = PlayerId::new(1);

    fn at(x: f32) -> Option<Transform> {
        Some(Transform::new([x, 0.0, 0.0], 0.0).unwrap())
    }

    const HEADER: Header = Header {
        time: 0,
        revision: 1,
        epoch: 0,
    };

    /// What a game makes of the views it is sent.
    #[derive(Default)]
    struct Game {
        views: Baselines<Seen>,
        newest: u32,
    }

    impl Game {
        fn read(&mut self, bytes: &[u8]) -> View {
            let view = View::decode(bytes, |n| self.views.get(n)).unwrap();
            let base = (view.base != 0)
                .then(|| self.views.get(view.base))
                .flatten();
            self.views.keep(view.number, view.seen(base.as_ref()));
            self.newest = view.number;
            view
        }

        fn known(&self) -> Seen {
            self.views.get(self.newest).unwrap()
        }
    }

    fn car(registry: &mut Registry, x: f32) -> EntityId {
        registry
            .create(
                Kind::Vehicle,
                7,
                &Body::at([x, 0.0, 0.0], 0.0),
                Origin::Resource("test".into()),
            )
            .unwrap()
    }

    #[test]
    fn players_enter_near_and_leave_only_well_beyond() {
        let (a, b) = (PlayerId::new(2), PlayerId::new(3));
        let none = Registry::default();
        let mut viewer = Viewer::default();
        viewer.view(
            ME,
            at(0.0),
            (&[(a, at(260.0)), (b, at(10.0))], &none),
            HEADER,
            0,
        );
        assert_eq!(viewer.shown().iter().copied().collect::<Vec<_>>(), [b]);
        viewer.view(
            ME,
            at(0.0),
            (&[(a, at(240.0)), (b, at(10.0))], &none),
            HEADER,
            0,
        );
        assert!(viewer.shown().contains(&a));
        // Between the two radii a player in view stays.
        viewer.view(
            ME,
            at(0.0),
            (&[(a, at(270.0)), (b, at(10.0))], &none),
            HEADER,
            0,
        );
        assert!(viewer.shown().contains(&a));
        viewer.view(
            ME,
            at(0.0),
            (&[(a, at(280.0)), (b, at(10.0))], &none),
            HEADER,
            0,
        );
        assert!(!viewer.shown().contains(&a));
        // A viewer without a pose sees nobody.
        viewer.view(ME, None, (&[(b, at(10.0))], &none), HEADER, 0);
        assert!(viewer.shown().is_empty());
    }

    #[test]
    fn a_crowd_beyond_what_a_view_lists_gives_the_nearest_and_deltas_stay_readable() {
        let none = Registry::default();
        let mut viewer = Viewer::default();
        let mut game = Game::default();
        let crowd: Vec<(PlayerId, Option<Transform>)> = (0..100u64)
            .map(|i| (PlayerId::new(i + 2), at(1.0 + i as f32)))
            .collect();
        let first = viewer.view(ME, at(0.0), (&crowd, &none), HEADER, 0);
        let view = game.read(&first);
        assert_eq!(view.players.len(), MAX_VIEW);
        assert_eq!(view.players[0].0, PlayerId::new(2), "the nearest first");
        assert_eq!(viewer.shown().len(), MAX_VIEW);
        // They move; deltas against what the game confirmed read as they should.
        let moved: Vec<_> = crowd
            .iter()
            .map(|(id, _)| (*id, at(101.0 - (id.get() - 2) as f32)))
            .collect();
        for ack in [1, 2] {
            let bytes = viewer.view(ME, at(0.0), (&moved, &none), HEADER, ack);
            let view = game.read(&bytes);
            assert_eq!(view.players.len(), MAX_VIEW);
            assert_eq!(view.players[0].0, PlayerId::new(101));
        }
    }

    #[test]
    fn views_are_deltas_against_what_the_game_confirmed() {
        let a = PlayerId::new(2);
        let none = Registry::default();
        let mut viewer = Viewer::default();
        let mut game = Game::default();
        let first = viewer.view(ME, at(0.0), (&[(a, at(5.0))], &none), HEADER, 0);
        assert_eq!(game.read(&first).base, 0);
        // Confirmed: the next is a delta, and a still player costs two bytes.
        let second = viewer.view(ME, at(0.0), (&[(a, at(5.0))], &none), HEADER, 1);
        let view = game.read(&second);
        assert_eq!(view.base, 1);
        assert_eq!(second.len(), first.len() - (12 + 2 + 6 + 3 + 8 + 1 + 1));
        assert_eq!(view.players[0].1, Some(Packed::pack(at(5.0).unwrap())));
        // A confirmation the server no longer has gets a full view.
        let third = viewer.view(ME, at(0.0), (&[(a, at(5.0))], &none), HEADER, 999);
        assert_eq!(game.read(&third).base, 0);
        assert_eq!(third.len(), first.len());
    }

    #[test]
    fn entities_come_and_go_with_range_and_cost_nothing_at_rest() {
        let mut registry = Registry::default();
        let near = car(&mut registry, 100.0);
        let edge = car(&mut registry, 260.0);
        let mut viewer = Viewer::default();
        let mut game = Game::default();
        let first = viewer.view(ME, at(0.0), (&[], &registry), HEADER, 0);
        let view = game.read(&first);
        assert_eq!(view.entities.len(), 1);
        assert!(game.known().entities.contains_key(&near));
        // Confirmed and at rest: nothing more.
        let rest = viewer.view(ME, at(0.0), (&[], &registry), HEADER, 1);
        assert!(game.read(&rest).entities.is_empty());
        assert_eq!(rest.len(), 34 + 2);
        // Walking toward the edge: it enters at 250 m, stays to 275 m, then is forgotten.
        viewer.view(ME, at(15.0), (&[], &registry), HEADER, 2);
        assert!(viewer.entities_in_range().contains(&edge));
        viewer.view(ME, at(-10.0), (&[], &registry), HEADER, 2);
        assert!(viewer.entities_in_range().contains(&edge));
        let gone = viewer.view(ME, at(-20.0), (&[], &registry), HEADER, 2);
        assert!(!viewer.entities_in_range().contains(&edge));
        // The game confirmed view 2, which did not have it: nothing to forget.
        game.read(&gone);
        assert!(!game.known().entities.contains_key(&edge));
        // Deleted while known: the game is told to forget it.
        let number = game.newest;
        registry.remove(near);
        let deleted = viewer.view(ME, at(0.0), (&[], &registry), HEADER, number);
        let view = game.read(&deleted);
        assert_eq!(view.entities, vec![(near, None)]);
        assert!(game.known().entities.is_empty());
    }

    #[test]
    fn each_kind_has_its_range_and_its_share_of_a_full_view() {
        use romevi_session::entity::{Detail, ObjectDetail, PedDetail, Role};
        let mut registry = Registry::default();
        let make = |registry: &mut Registry, kind: Kind, x: f32| {
            let detail = match kind {
                Kind::Vehicle => Detail::None,
                Kind::Ped => Detail::Ped(PedDetail::default()),
                Kind::Object => Detail::Object(ObjectDetail::new(Role::Prop, 0)),
            };
            registry
                .create_with(
                    kind,
                    7,
                    &Body::at([x, 0.0, 0.0], 0.0),
                    Origin::Resource("test".into()),
                    detail,
                )
                .unwrap()
        };
        // At 220 m: a vehicle is in range, a ped and an object are not.
        let far: Vec<EntityId> = [Kind::Vehicle, Kind::Ped, Kind::Object]
            .into_iter()
            .map(|kind| make(&mut registry, kind, 220.0))
            .collect();
        // Many of each nearby: more than one view carries.
        let mut near = BTreeMap::new();
        for n in 0..40 {
            for kind in [Kind::Vehicle, Kind::Ped, Kind::Object] {
                near.insert(make(&mut registry, kind, n as f32), kind);
            }
        }
        let mut viewer = Viewer::default();
        let mut game = Game::default();
        let bytes = viewer.view(ME, at(0.0), (&[], &registry), HEADER, 0);
        assert!(bytes.len() <= datagram::CHUNK, "{}", bytes.len());
        let view = game.read(&bytes);
        let count = |kind: Kind| {
            view.entities
                .iter()
                .filter(|(id, _)| near.get(id) == Some(&kind))
                .count()
        };
        // Each kind gets some of a full view, though the nearest of all are of every kind.
        let (cars, peds, objects) = (count(Kind::Vehicle), count(Kind::Ped), count(Kind::Object));
        assert!(
            cars > 0 && peds > 0 && objects > 0,
            "{cars} {peds} {objects}"
        );
        assert!(cars >= objects, "vehicles have the larger share");
        let mut ack = view.number;
        for _ in 0..20 {
            let bytes = viewer.view(ME, at(0.0), (&[], &registry), HEADER, ack);
            ack = game.read(&bytes).number;
        }
        let known = game.known();
        assert!(known.entities.contains_key(&far[0]), "a vehicle at 220 m");
        assert!(!known.entities.contains_key(&far[1]), "not a ped");
        assert!(!known.entities.contains_key(&far[2]), "not an object");
        assert_eq!(
            known.entities.len(),
            near.len() + 1,
            "everything near, in turn"
        );
    }

    #[test]
    fn a_view_takes_what_fits_the_most_pressing_first_and_the_rest_in_turn() {
        let mut registry = Registry::default();
        let mut cars: Vec<EntityId> = (0..40).map(|n| car(&mut registry, n as f32)).collect();
        let mut viewer = Viewer::default();
        let mut game = Game::default();
        let mut ack = 0;
        let mut rounds = 0;
        while game
            .views
            .latest()
            .is_none_or(|_| game.known().entities.len() < cars.len())
        {
            let bytes = viewer.view(ME, at(0.0), (&[], &registry), HEADER, ack);
            assert!(bytes.len() <= datagram::CHUNK, "{}", bytes.len());
            let view = game.read(&bytes);
            ack = view.number;
            rounds += 1;
            assert!(rounds < 10);
        }
        assert!(rounds > 1, "40 vehicles do not fit one datagram");
        // The nearest came first.
        cars.sort();
        assert!(game.views.get(1).unwrap().entities.contains_key(&cars[0]));
        // The vehicle the viewer drives is sent before everything nearer.
        let driven = car(&mut registry, 200.0);
        let now = std::time::Instant::now();
        registry.sit(ME, driven, -1, None, true, now).unwrap();
        for id in &cars {
            registry
                .change(*id, |body| {
                    body.position[2] = 1.0;
                    body.rotation = [1.0, 2.0, 3.0];
                    body.velocity = [1.0, 2.0, 3.0];
                })
                .unwrap();
        }
        let bytes = viewer.view(ME, at(0.0), (&[], &registry), HEADER, ack);
        let view = game.read(&bytes);
        assert_eq!(view.entities[0].0, driven);
        assert!(view.entities.len() < cars.len());
    }

    #[test]
    fn the_simulator_is_not_sent_its_own_motion_unless_the_server_overrides_it() {
        let mut registry = Registry::default();
        let id = car(&mut registry, 10.0);
        let now = std::time::Instant::now();
        registry.sit(ME, id, -1, None, true, now).unwrap();
        let mut viewer = Viewer::default();
        let mut game = Game::default();
        let first = viewer.view(ME, at(0.0), (&[], &registry), HEADER, 0);
        let view = game.read(&first);
        assert_eq!(view.entities[0].1.as_ref().unwrap().simulator, ME.get());
        // Its game drives it on: the server takes the reports, and sends none of it back.
        let generation = registry.get(id).unwrap().generation;
        let mut body = registry.get(id).unwrap().body;
        body.position[0] = 20.0f32.to_bits();
        assert!(registry.report(
            ME,
            1,
            &romevi_session::entity::Report {
                id,
                generation,
                body
            }
        ));
        let quiet = viewer.view(ME, at(0.0), (&[], &registry), HEADER, 1);
        assert!(game.read(&quiet).entities.is_empty());
        // Someone else's view has it moving.
        let mut other = Viewer::default();
        let mut theirs = Game::default();
        let bytes = other.view(PlayerId::new(2), at(0.0), (&[], &registry), HEADER, 0);
        theirs.read(&bytes);
        assert_eq!(theirs.known().entities[&id].body.position()[0], 20.0);
        // A resource moves it: a new generation, and the server's state goes to the driver.
        registry
            .change(id, |body| body.position = [50.0, 0.0, 0.0])
            .unwrap();
        let moved = viewer.view(ME, at(0.0), (&[], &registry), HEADER, 2);
        let view = game.read(&moved);
        let entry = view.entities[0].1.as_ref().unwrap();
        assert_eq!(entry.body.position()[0], 50.0);
        assert_eq!(entry.generation, generation + 1);
    }
}
