// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's view of the others: chosen, encoded as deltas, and what the game confirmed.
use std::collections::{BTreeMap, BTreeSet};

use romevi_session::{
    Error, PlayerId, Transform, datagram,
    entity::{EntityId, Kind},
    state::{Baselines, MAX_VIEW, Packed, Seen, Sync, View, entity_entry_size},
};

#[cfg(test)]
use super::candidates;
use super::{Candidate, ENTER_RADIUS, LEAVE_RADIUS, MIN_ENTITY_ROOM, budget, radii};
#[cfg(test)]
use crate::world::entities::Registry;

/// One viewer's side of the deltas.
#[derive(Default)]
pub(crate) struct Viewer {
    /// The number of the last view made for this viewer.
    pub(super) number: u32,
    /// What the game knew after each recent view, by number: the baselines of the next deltas.
    pub(super) sent: Baselines<Seen>,
    /// The viewer's game's own recent samples, by number: the baselines of its deltas.
    pub(super) samples: Baselines<Option<Packed>>,
    /// The last sample of the game's that was decoded.
    pub(super) acked: u32,
    /// Who is in view now.
    pub(super) shown: BTreeSet<PlayerId>,
    /// The entities in range now (sent or waiting for room).
    pub(super) entities: BTreeSet<EntityId>,
    /// How many views each changed entity waited for room.
    pub(super) waited: BTreeMap<EntityId, u32>,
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
    pub(super) fn entities(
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

pub(super) fn distance(a: Transform, b: Transform) -> f32 {
    crate::world::entities::distance(a.position(), b.position())
}
