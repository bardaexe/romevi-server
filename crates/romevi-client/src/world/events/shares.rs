// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the hosted event's script made in this game, on its way to being shared: found, proposed,
//! taken or refused. No game calls here.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::entity::{EntityId, Kind};
use romevi_session::packet::MAX_EVENT_PROPOSALS;

/// One the script does not own is asked about again after this: a script takes things over.
const ASK_AGAIN: Duration = Duration::from_secs(5);
/// One the server refused is proposed again after this.
const PROPOSE_AGAIN: Duration = Duration::from_secs(30);
/// An answer that did not come within this is not waited for.
const ANSWER_WITHIN: Duration = Duration::from_secs(5);

/// Where one of the script's own is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Found once: it is proposed when the next census finds it too.
    Found,
    /// Proposed under this number, and when.
    Proposed(u32, Instant),
    /// The server took it.
    Shared(EntityId),
    /// The server did not, and when.
    Refused(Instant),
}

/// One of the script's own.
#[derive(Clone, Copy, Debug)]
pub(super) struct Own {
    pub(super) guid: u128,
    pub(super) kind: Kind,
    pub(super) model: u64,
    stage: Stage,
}

/// Everything known of what is in the game while an event is hosted, by pool handle.
#[derive(Debug, Default)]
pub(super) struct Shares {
    own: BTreeMap<u32, Own>,
    /// What the script does not own, and when that was asked.
    others: BTreeMap<u32, Instant>,
    /// Shared entities claimed for the event, and when.
    claimed: BTreeMap<EntityId, Instant>,
    /// Where the server has the event's people: in a vehicle's seat, or on foot.
    seats: BTreeMap<EntityId, Option<(EntityId, i8)>>,
    references: u32,
    /// Whether this game build has the number plate's layout, once it was checked.
    plates: Option<bool>,
    /// How many the server refused, for the log.
    refused: u32,
}

impl Shares {
    /// Whether a vehicle's number plate can be read in this game build: checked once.
    pub(super) fn plates(&mut self, image: &romevi_game::image::Image) -> bool {
        *self
            .plates
            .get_or_insert_with(|| romevi_game::entities::number_plate::supported(image))
    }

    /// A census found `handles`: what is gone is forgotten, and who is still to be asked about.
    pub(super) fn census(&mut self, handles: &BTreeSet<u32>, now: Instant) -> Vec<u32> {
        self.own.retain(|handle, _| handles.contains(handle));
        self.others.retain(|handle, asked| {
            handles.contains(handle) && now.saturating_duration_since(*asked) < ASK_AGAIN
        });
        handles
            .iter()
            .filter(|handle| !self.own.contains_key(handle) && !self.others.contains_key(handle))
            .copied()
            .collect()
    }

    /// The script does not own `handle`.
    pub(super) fn not_own(&mut self, handle: u32, now: Instant) {
        self.others.insert(handle, now);
    }

    /// The script owns `handle`.
    pub(super) fn found(&mut self, handle: u32, guid: u128, kind: Kind, model: u64) {
        self.own.entry(handle).or_insert(Own {
            guid,
            kind,
            model,
            stage: Stage::Found,
        });
    }

    /// What is to be proposed now, of `nearest` (handles, the nearest first): each found by an
    /// earlier census, at most as many as one report takes.
    pub(super) fn due(
        &self,
        nearest: &[u32],
        fresh: &BTreeSet<u32>,
        now: Instant,
    ) -> Vec<(u32, Own)> {
        let waits = |own: &Own| match own.stage {
            Stage::Found => false,
            Stage::Proposed(_, at) => now.saturating_duration_since(at) < ANSWER_WITHIN,
            Stage::Shared(_) => true,
            Stage::Refused(at) => now.saturating_duration_since(at) < PROPOSE_AGAIN,
        };
        nearest
            .iter()
            .filter(|handle| !fresh.contains(handle))
            .filter_map(|handle| Some((*handle, *self.own.get(handle)?)))
            .filter(|(_, own)| !waits(own))
            .take(MAX_EVENT_PROPOSALS)
            .collect()
    }

    /// `handle` is proposed: its number.
    pub(super) fn proposed(&mut self, handle: u32, now: Instant) -> u32 {
        self.references = self.references.wrapping_add(1).max(1);
        if let Some(own) = self.own.get_mut(&handle) {
            own.stage = Stage::Proposed(self.references, now);
        }
        self.references
    }

    /// The server's answer.
    pub(super) fn answered(
        &mut self,
        accepted: &[(u32, u32)],
        refused: &[(u32, u32)],
        now: Instant,
    ) {
        for (reference, entity) in accepted {
            let entity = EntityId::new(u64::from(*entity));
            if let (Some(own), Some(entity)) = (self.of_reference(*reference), entity) {
                own.stage = Stage::Shared(entity);
            }
        }
        for (reference, code) in refused {
            if let Some(own) = self.of_reference(*reference) {
                own.stage = Stage::Refused(now);
                self.refused += 1;
                tracing::debug!("world events: an entity was refused ({code})");
            }
        }
    }

    fn of_reference(&mut self, reference: u32) -> Option<&mut Own> {
        self.own
            .values_mut()
            .find(|own| matches!(own.stage, Stage::Proposed(asked, _) if asked == reference))
    }

    /// The script's own the server took, with their shared ids.
    pub(super) fn shared(&self) -> impl Iterator<Item = (EntityId, &Own)> {
        self.own.values().filter_map(|own| match own.stage {
            Stage::Shared(id) => Some((id, own)),
            _ => None,
        })
    }

    /// The handles of the script's own the server took that are still in the game (`valid`).
    pub(super) fn live(&self, valid: impl Fn(u128) -> bool) -> Vec<u32> {
        self.own
            .iter()
            .filter(|(_, own)| matches!(own.stage, Stage::Shared(_)) && valid(own.guid))
            .map(|(handle, _)| *handle)
            .collect()
    }

    /// Whether shared entity `id`, which the script took over, is to be claimed now.
    pub(super) fn claim(&mut self, id: EntityId, now: Instant) -> bool {
        let due = self
            .claimed
            .get(&id)
            .is_none_or(|at| now.saturating_duration_since(*at) >= ASK_AGAIN);
        if due {
            self.claimed.insert(id, now);
        }
        due
    }

    /// The event's person `ped` sits in `seat` now (none: on foot): whether the server is to be
    /// told.
    pub(super) fn seated(&mut self, ped: EntityId, seat: Option<(EntityId, i8)>) -> bool {
        self.seats.insert(ped, seat).unwrap_or(None) != seat
    }

    /// How many were taken and refused, for the log.
    pub(super) fn counts(&self) -> (usize, u32) {
        (self.shared().count(), self.refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PED: u32 = 11;
    const CAR: u32 = 12;
    const STRANGER: u32 = 13;

    fn id(number: u32) -> EntityId {
        EntityId::new(u64::from(romevi_session::entity::ENTITY_BASE + number)).unwrap()
    }

    fn found(shares: &mut Shares) {
        shares.found(PED, 1, Kind::Ped, 100);
        shares.found(CAR, 2, Kind::Vehicle, 200);
    }

    #[test]
    fn what_two_censuses_found_is_proposed_nearest_first_and_once() {
        let now = Instant::now();
        let mut shares = Shares::default();
        let handles = BTreeSet::from([PED, CAR, STRANGER]);
        assert_eq!(shares.census(&handles, now), [PED, CAR, STRANGER]);
        found(&mut shares);
        shares.not_own(STRANGER, now);
        let fresh = BTreeSet::from([PED, CAR]);
        assert!(
            shares.due(&[CAR, PED], &fresh, now).is_empty(),
            "found once"
        );
        // The next census: nobody is asked about again yet.
        assert!(shares.census(&handles, now).is_empty());
        let due = shares.due(&[CAR, PED, STRANGER], &BTreeSet::new(), now);
        assert_eq!(
            due.iter().map(|(handle, _)| *handle).collect::<Vec<_>>(),
            [CAR, PED]
        );
        for (handle, _) in due {
            shares.proposed(handle, now);
        }
        assert!(shares.due(&[CAR, PED], &BTreeSet::new(), now).is_empty());
        // A script may take over what it did not own.
        assert_eq!(shares.census(&handles, now + ASK_AGAIN), [STRANGER]);
    }

    #[test]
    fn the_answer_shares_one_and_leaves_the_other_for_later() {
        let now = Instant::now();
        let mut shares = Shares::default();
        found(&mut shares);
        let ped = shares.proposed(PED, now);
        let car = shares.proposed(CAR, now);
        shares.answered(&[(ped, id(1).get())], &[(car, 5), (99, 5)], now);
        assert_eq!(
            shares
                .shared()
                .map(|(id, own)| (id, own.guid))
                .collect::<Vec<_>>(),
            [(id(1), 1)]
        );
        assert_eq!(shares.counts(), (1, 1));
        let nearest = [PED, CAR];
        assert!(shares.due(&nearest, &BTreeSet::new(), now).is_empty());
        let later = shares.due(&nearest, &BTreeSet::new(), now + PROPOSE_AGAIN);
        assert_eq!(later.len(), 1);
        assert_eq!(later[0].0, CAR);
        // Gone from the game: forgotten.
        shares.census(&BTreeSet::from([CAR]), now);
        assert_eq!(shares.shared().count(), 0);
    }

    #[test]
    fn an_answer_that_never_came_is_asked_for_again() {
        let now = Instant::now();
        let mut shares = Shares::default();
        found(&mut shares);
        shares.proposed(PED, now);
        let again = shares.due(&[PED], &BTreeSet::new(), now + ANSWER_WITHIN);
        assert_eq!(again.len(), 1);
    }

    #[test]
    fn a_seat_is_told_when_it_changes() {
        let mut shares = Shares::default();
        assert!(!shares.seated(id(1), None), "on foot, as the server has it");
        assert!(shares.seated(id(1), Some((id(2), -1))));
        assert!(!shares.seated(id(1), Some((id(2), -1))));
        assert!(shares.seated(id(1), None));
    }

    #[test]
    fn a_claim_is_made_once_in_a_while() {
        let now = Instant::now();
        let mut shares = Shares::default();
        assert!(shares.claim(id(1), now) && !shares.claim(id(1), now));
        assert!(shares.claim(id(1), now + ASK_AGAIN));
    }
}
