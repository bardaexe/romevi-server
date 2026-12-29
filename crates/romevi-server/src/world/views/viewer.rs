// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's view of the others: chosen, encoded as deltas, and what the game confirmed.
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use romevi_session::{
    Error, PlayerId, Transform, datagram,
    entity::{EntityId, Kind, PackedEntity},
    state::{self, Baselines, MAX_VIEW, Packed, Seen, Sync, View, entity_entry_size},
};

#[cfg(test)]
use super::candidates;
use super::{Candidate, ENTER_RADIUS, LEAVE_RADIUS, MIN_ENTITY_ROOM, budget, radii};
#[cfg(test)]
use crate::world::entities::Registry;

/// The whole of a view's entity room, in the percent `budget` gives each kind.
const PERCENT: usize = 100;

/// An entity whose state a view would send.
struct Change {
    /// What the viewer simulates or sits in: sent first, whatever the budget.
    urgent: bool,
    distance: f32,
    id: EntityId,
    state: PackedEntity,
    kind: Kind,
    /// Its entry's size in the view, in bytes.
    size: usize,
}

/// One viewer's side of the deltas.
#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
pub(crate) struct Viewer {
    /// The number of the last view made for this viewer.
    pub(super) number: u32,
    /// What the game knew after each recent view, by number: the baselines of the next deltas.
    pub(super) sent: Baselines<Seen>,
    /// When each of them was made, in the server's milliseconds.
    pub(super) made: Baselines<u32>,
    /// The viewer's game's own recent samples, by number: the baselines of its deltas.
    pub(super) samples: Baselines<Option<Packed>>,
    /// The last sample of the game's that was decoded.
    pub(super) acked: u32,
    /// Who is in view now.
    pub(super) shown: BTreeSet<PlayerId>,
    /// Who the game was shown on the connection its player came back from, until this one has its
    /// first view of the world.
    pub(super) before: Option<BTreeSet<PlayerId>>,
    /// The entities in range now (sent or waiting for room).
    pub(super) entities: BTreeSet<EntityId>,
    /// How many views each changed entity waited for room.
    pub(super) waited: BTreeMap<EntityId, u32>,
    /// The bytes of the last view's header and players: the rest were its entities.
    pub(super) players_bytes: usize,
    /// Sight's pairs: what this viewer can see (`crate::world::sight`).
    pub(super) pairs: crate::world::sight::Pairs,
    /// Which of the game's syncs are answered.
    pub(crate) answers: super::brisk::Answers,
    /// What left this view lately, and when: what a hit on it is judged against.
    pub(super) dropped: BTreeMap<crate::world::sight::Subject, std::time::Instant>,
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
    /// (`ack`). Every view the tests make is also made by the old encoder
    /// (`super::reference`) on a copy of this viewer: the bytes and what the viewer keeps must
    /// be the same.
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
        let mut copy = self.clone();
        let expected = super::reference::view_of(&mut copy, at, (others, &candidates), header, ack);
        let bytes = self.view_of(at, (others, &candidates), header, ack);
        assert_eq!(
            bytes, expected,
            "the view is encoded as the old encoder did"
        );
        assert!(
            super::reference::same(self, &copy),
            "the viewer keeps the same"
        );
        bytes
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
        if at.is_some() {
            self.before = None;
        }
        self.number = self.number.wrapping_add(1).max(1);
        let base = self.base(ack, header.time);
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
        // The players' part is encoded once: its length is the room it leaves the entities,
        // which are then written after it.
        let mut bytes = view.encode_players(base.as_ref());
        self.players_bytes = bytes.len();
        let room = datagram::CHUNK
            .saturating_sub(bytes.len())
            .max(MIN_ENTITY_ROOM);
        view.entities = self.entities(at, candidates, base.as_ref(), room);
        self.sent.keep(view.number, view.seen(base.as_ref()));
        self.made.keep(view.number, header.time);
        view.append_entities(&mut bytes, base.as_ref());
        bytes
    }

    /// What the game knew after view `ack`, for the view numbered [`Viewer::number`] made at `now`:
    /// none when its end may not have that one any more.
    pub(super) fn base(&self, ack: u32, now: u32) -> Option<Seen> {
        let ago = Duration::from_millis(now.wrapping_sub(self.made.get(ack)?).into());
        let behind = self.number.wrapping_sub(ack);
        (ack != 0 && state::everyone_keeps(behind, ago))
            .then(|| self.sent.get(ack))
            .flatten()
    }

    /// The entity entries of the next view: the ones to forget, then as many changed ones as
    /// `room` holds, most pressing first.
    pub(super) fn entities(
        &mut self,
        at: Option<Transform>,
        candidates: &[Candidate],
        base: Option<&Seen>,
        room: usize,
    ) -> Vec<(EntityId, Option<PackedEntity>)> {
        let mut in_range = BTreeSet::new();
        let mut changed = if at.is_some() {
            self.changed(candidates, base, &mut in_range)
        } else {
            Vec::new()
        };
        // What the game knew of that is out of range now leaves its view.
        let mut entries: Vec<_> = base
            .map(|base| {
                base.entities
                    .keys()
                    .filter(|id| !in_range.contains(id))
                    .map(|id| (*id, None))
                    .collect()
            })
            .unwrap_or_default();
        let room = room.saturating_sub(
            entries
                .iter()
                .map(|(id, _)| entity_entry_size(*id, None, None))
                .sum::<usize>(),
        );
        self.by_priority(&mut changed);
        self.fill(changed, &mut entries, room);
        self.waited.retain(|id, _| in_range.contains(id));
        self.entities = in_range;
        entries
    }

    /// The candidates in range whose state the game does not have yet; each one in range is
    /// added to `in_range`.
    fn changed(
        &mut self,
        candidates: &[Candidate],
        base: Option<&Seen>,
        in_range: &mut BTreeSet<EntityId>,
    ) -> Vec<Change> {
        let mut changed = Vec::new();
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
                && let Some(known) = known.filter(|known| known.generation == state.generation)
            {
                state.body = known.body;
            }
            let size = entity_entry_size(id, Some(&state), known);
            if size == 0 {
                self.waited.remove(&id);
                continue;
            }
            changed.push(Change {
                urgent: simulating || candidate.seated,
                distance: candidate.distance,
                id,
                state,
                kind: candidate.kind,
                size,
            });
        }
        changed
    }

    /// Urgent first, then the nearest, a change that waited counting as nearer.
    fn by_priority(&self, changed: &mut [Change]) {
        let priority = |change: &Change| {
            let waited = self.waited.get(&change.id).copied().unwrap_or(0) as f32;
            (!change.urgent, change.distance / (1.0 + waited))
        };
        changed.sort_by(|a, b| {
            let (a, b) = (priority(a), priority(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
    }

    /// First each kind within its budget (what the viewer simulates or sits in within none),
    /// then whatever is left in the order of priority; what does not fit waits a view more.
    fn fill(
        &mut self,
        changed: Vec<Change>,
        entries: &mut Vec<(EntityId, Option<PackedEntity>)>,
        mut room: usize,
    ) {
        let total = room;
        let mut spent: BTreeMap<Kind, usize> = BTreeMap::new();
        let mut later = Vec::new();
        for change in changed {
            let used = spent.entry(change.kind).or_default();
            let within_budget = *used + change.size <= total * budget(change.kind) / PERCENT;
            if change.size <= room && (change.urgent || within_budget) {
                room -= change.size;
                *used += change.size;
                self.waited.remove(&change.id);
                entries.push((change.id, Some(change.state)));
            } else {
                later.push(change);
            }
        }
        let mut deferred = Vec::new();
        for change in later {
            if change.size <= room {
                room -= change.size;
                self.waited.remove(&change.id);
                entries.push((change.id, Some(change.state)));
            } else {
                deferred.push(change.id);
            }
        }
        for id in deferred {
            *self.waited.entry(id).or_default() += 1;
        }
    }

    /// Who this viewer is sent now.
    pub(crate) fn shown(&self) -> &BTreeSet<PlayerId> {
        &self.shown
    }

    /// How many players and entities the last view showed.
    pub(crate) fn listing(&self) -> usize {
        self.shown.len() + self.entities.len()
    }

    /// The viewer of a player who comes back on a new connection: its game starts with nothing,
    /// but whom the player sees did not change by that.
    pub(crate) fn after(old: &Self) -> Self {
        Self {
            before: Some(old.sighted().clone()),
            ..Self::default()
        }
    }

    /// Whom the player sees, as resources are told it: who is sent now, or was before the
    /// connection was taken up again.
    pub(crate) fn sighted(&self) -> &BTreeSet<PlayerId> {
        self.before.as_ref().unwrap_or(&self.shown)
    }

    /// The entities in this viewer's range now.
    pub(crate) fn entities_in_range(&self) -> &BTreeSet<EntityId> {
        &self.entities
    }

    /// Of the last view's bytes, how many were its header and its players' entries.
    pub(crate) fn players_bytes(&self) -> usize {
        self.players_bytes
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

pub(super) fn distance(a: Transform, b: Transform) -> f32 {
    crate::world::entities::distance(a.position(), b.position())
}
