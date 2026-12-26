// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The table of fastenings by subject, and the orders that tell the games of it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use romevi_session::Order;
use romevi_session::order::{Fastened, Fastening};

use romevi_session::entity::EntityId;

use super::{CARRIED_GRACE, FOLLOW_EVERY, How, MAX_DEPTH};

/// Who is fastened to what, by subject (a player's id or an entity's): their target (a player's id or an
/// entity's) and how.
#[derive(Debug, Default)]
pub(crate) struct Fastenings {
    by_subject: BTreeMap<u64, (u64, How)>,
    /// Each fastened entity and what it hangs from in the end: found again whenever a fastening
    /// changes, since every view asks for it.
    roots: Arc<[(EntityId, u64)]>,
    /// When each subject was last let go: their motion is carried for [`CARRIED_GRACE`] after.
    released: BTreeMap<u64, Instant>,
    /// Whether a subject was let go with no decision to carry the news (their player left): told
    /// to the games at the next [`Fastenings::take_unsaid`].
    unsaid: bool,
    /// When the fastened entities were last looked at ([`Fastenings::entities_due`]).
    followed: Option<Instant>,
}

impl Fastenings {
    /// Nothing fastened and nothing waiting to be told.
    pub(crate) fn is_empty(&self) -> bool {
        self.by_subject.is_empty() && !self.unsaid
    }

    /// What `subject` is fastened to, and how.
    pub(crate) fn of(&self, subject: u64) -> Option<(u64, How)> {
        self.by_subject.get(&subject).copied()
    }

    /// The subjects fastened directly to `target`, by id.
    pub(crate) fn attached_to(&self, target: u64) -> Vec<u64> {
        self.by_subject
            .iter()
            .filter(|(_, (to, _))| *to == target)
            .map(|(subject, _)| *subject)
            .collect()
    }

    /// The fastened entities and their targets, when they are due to be looked at at `now`
    /// (every [`FOLLOW_EVERY`]); none otherwise.
    pub(crate) fn entities_due(&mut self, now: Instant) -> Vec<(EntityId, u64)> {
        let due = !self.by_subject.is_empty()
            && self
                .followed
                .is_none_or(|last| now.saturating_duration_since(last) >= FOLLOW_EVERY);
        if !due {
            return Vec::new();
        }
        self.followed = Some(now);
        self.by_subject
            .iter()
            .filter_map(|(subject, (target, _))| Some((EntityId::new(*subject)?, *target)))
            .collect()
    }

    /// Each fastened entity and what it hangs from in the end, up the chain: a view shows the
    /// one exactly when it shows the other.
    pub(crate) fn roots(&self) -> Arc<[(EntityId, u64)]> {
        Arc::clone(&self.roots)
    }

    /// [`Fastenings::roots`], found link by link.
    fn find_roots(&self) -> Arc<[(EntityId, u64)]> {
        self.by_subject
            .iter()
            .filter_map(|(subject, (target, _))| {
                let mut root = *target;
                for _ in 0..MAX_DEPTH {
                    let Some((next, _)) = self.by_subject.get(&root) else {
                        break;
                    };
                    root = *next;
                }
                Some((EntityId::new(*subject)?, root))
            })
            .collect()
    }

    /// Every fastening as `(subject, target)`. Test-only.
    #[cfg(test)]
    pub(crate) fn pairs(&self) -> Vec<(u64, u64)> {
        self.by_subject
            .iter()
            .map(|(subject, (target, _))| (*subject, *target))
            .collect()
    }

    /// Whether fastening `subject` to `target` is refused as `invalid`: to themselves, to
    /// something fastened to them (directly or through others), or a chain longer than
    /// [`MAX_DEPTH`].
    pub(crate) fn invalid(&self, subject: u64, target: u64) -> bool {
        if subject == target {
            return true;
        }
        // Up from the target: the links above it, and whether the subject is among them.
        let (mut above, mut at) = (0, target);
        while let Some((next, _)) = self.by_subject.get(&at) {
            if *next == subject || above > MAX_DEPTH {
                return true;
            }
            above += 1;
            at = *next;
        }
        above + 1 + self.below(subject, 0) > MAX_DEPTH
    }

    /// The longest chain of subjects hanging from `target`, `depth` links down so far.
    fn below(&self, target: u64, depth: usize) -> usize {
        if depth > MAX_DEPTH {
            return depth;
        }
        self.attached_to(target)
            .into_iter()
            .filter(|subject| *subject != target)
            .map(|subject| 1 + self.below(subject, depth + 1))
            .max()
            .unwrap_or(0)
    }

    /// Fasten `subject` to `target`, replacing what they had: the order for the games.
    pub(crate) fn fasten(&mut self, subject: u64, target: u64, how: How) -> Order {
        self.by_subject.insert(subject, (target, how));
        self.roots = self.find_roots();
        self.released.remove(&subject);
        self.order()
    }

    /// Let `subject` go at `now`: what they were fastened to, and the order for the games. None
    /// when they were fastened to nothing.
    pub(crate) fn unfasten(&mut self, subject: u64, now: Instant) -> Option<(u64, Order)> {
        let (target, _) = self.by_subject.remove(&subject)?;
        self.roots = self.find_roots();
        self.released.insert(subject, now);
        Some((target, self.order()))
    }

    /// Player `subject` left: their fastening goes without a hook, the games are told later.
    pub(crate) fn left(&mut self, subject: u64) {
        self.released.remove(&subject);
        if self.by_subject.remove(&subject).is_some() {
            self.unsaid = true;
            self.roots = self.find_roots();
        }
    }

    /// The order for the games when subjects were let go without one, once.
    pub(crate) fn take_unsaid(&mut self) -> Option<Order> {
        std::mem::take(&mut self.unsaid).then(|| self.order())
    }

    /// Whether `subject`'s motion is carried at `now`: fastened, or let go less than
    /// [`CARRIED_GRACE`] ago.
    pub(crate) fn carried(&self, subject: u64, now: Instant) -> bool {
        self.by_subject.contains_key(&subject)
            || self
                .released
                .get(&subject)
                .is_some_and(|released| now.saturating_duration_since(*released) < CARRIED_GRACE)
    }

    /// Forget the releases older than [`CARRIED_GRACE`] at `now`.
    pub(crate) fn forget_released(&mut self, now: Instant) {
        self.released
            .retain(|_, released| now.saturating_duration_since(*released) < CARRIED_GRACE);
    }

    /// Every fastening, by subject.
    pub(crate) fn all(&self) -> Vec<Fastening> {
        self.by_subject
            .iter()
            .map(|(subject, (target, how))| fastening(*subject, *target, *how))
            .collect()
    }

    /// Every fastening, for every game: each is told those it shows (`views/scope.rs`).
    fn order(&self) -> Order {
        Order::Fastened(Fastened { all: self.all() })
    }
}

/// One fastening as the order carries it.
fn fastening(subject: u64, target: u64, how: How) -> Fastening {
    Fastening {
        subject,
        target,
        bone: how.bone,
        offset: how.offset,
        rotation: how.rotation,
        collision: how.collision,
    }
}
