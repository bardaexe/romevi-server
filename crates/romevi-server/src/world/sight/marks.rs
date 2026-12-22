// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources set: subjects always shown, subjects hidden from everyone, a subject shown or
//! never shown to one viewer, and viewers who see all. Each mark is held by the resources that set it, and goes when the last
//! of them lets go or stops.
use std::collections::{BTreeMap, BTreeSet};

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

use super::Subject;

/// The most marks of each kind on the server, all resources together.
pub(crate) const MAX_MARKS: usize = 4096;

/// The resources holding one mark.
type Holders = BTreeSet<String>;

/// The resources' marks.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Marks {
    always: BTreeMap<Subject, Holders>,
    /// Sent to no game but those it is shown to by name and those that see all.
    hidden: BTreeMap<Subject, Holders>,
    /// (viewer, subject): shown (`true`) or never shown (`false`), and who holds it.
    shown_to: BTreeMap<(PlayerId, Subject), (bool, Holders)>,
    sees_all: BTreeMap<PlayerId, Holders>,
}

/// What the marks say of one pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    /// Nothing: sight decides.
    None,
    Shown,
    Never,
}

/// `resource` holds `key` in `holds` (`held`) or lets go; an entry nobody holds goes. False when
/// a new entry would pass [`MAX_MARKS`].
fn hold<K: Ord>(holds: &mut BTreeMap<K, Holders>, key: K, resource: &str, held: bool) -> bool {
    if held {
        if !holds.contains_key(&key) && holds.len() >= MAX_MARKS {
            return false;
        }
        holds.entry(key).or_default().insert(resource.to_owned());
    } else if let Some(by) = holds.get_mut(&key) {
        by.remove(resource);
        if by.is_empty() {
            holds.remove(&key);
        }
    }
    true
}

impl Marks {
    /// Nothing is marked.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.always.is_empty()
            && self.hidden.is_empty()
            && self.shown_to.is_empty()
            && self.sees_all.is_empty()
    }

    /// `resource` makes `subject` shown to everyone in range whatever stands between, or lets
    /// go. False at the limit.
    pub(crate) fn set_always(&mut self, subject: Subject, resource: &str, shown: bool) -> bool {
        hold(&mut self.always, subject, resource, shown)
    }

    /// Whether some resource holds `subject` always shown.
    pub(crate) fn always(&self, subject: Subject) -> bool {
        self.always.contains_key(&subject)
    }

    /// `resource` hides `subject` from everyone, or lets go. False at the limit.
    pub(crate) fn set_hidden(&mut self, subject: Subject, resource: &str, hidden: bool) -> bool {
        hold(&mut self.hidden, subject, resource, hidden)
    }

    /// Whether some resource hides `subject` from everyone.
    pub(crate) fn hidden(&self, subject: Subject) -> bool {
        self.hidden.contains_key(&subject)
    }

    /// `resource` makes `subject` always (`Some(true)`) or never (`Some(false)`) shown to
    /// `viewer`, or leaves it to sight (`None`). The last resource to set a pair decides it.
    /// False at the limit.
    pub(crate) fn set_shown_to(
        &mut self,
        (viewer, subject): (PlayerId, Subject),
        resource: &str,
        shown: Option<bool>,
    ) -> bool {
        let key = (viewer, subject);
        match shown {
            Some(shown) => {
                if !self.shown_to.contains_key(&key) && self.shown_to.len() >= MAX_MARKS {
                    return false;
                }
                let entry = self.shown_to.entry(key).or_default();
                entry.0 = shown;
                entry.1.insert(resource.to_owned());
            }
            None => {
                if let Some((_, by)) = self.shown_to.get_mut(&key) {
                    by.remove(resource);
                    if by.is_empty() {
                        self.shown_to.remove(&key);
                    }
                }
            }
        }
        true
    }

    /// What a resource set of `subject` for `viewer`, if anything.
    pub(crate) fn shown_to(&self, viewer: PlayerId, subject: Subject) -> Option<bool> {
        self.shown_to
            .get(&(viewer, subject))
            .map(|(shown, _)| *shown)
    }

    /// `resource` makes `viewer` see everything in range, or lets go. False at the limit.
    pub(crate) fn set_sees_all(&mut self, viewer: PlayerId, resource: &str, all: bool) -> bool {
        hold(&mut self.sees_all, viewer, resource, all)
    }

    /// Whether some resource lets `viewer` see everything in range.
    pub(crate) fn sees_all(&self, viewer: PlayerId) -> bool {
        self.sees_all.contains_key(&viewer)
    }

    /// What the marks say of `subject` for `viewer`: what is set of the two by name comes first,
    /// then hidden (which only a viewer who sees all sees through), then always shown.
    pub(crate) fn of(&self, viewer: PlayerId, subject: Subject) -> Mark {
        match self.shown_to(viewer, subject) {
            Some(false) => Mark::Never,
            Some(true) => Mark::Shown,
            None if self.hidden(subject) && !self.sees_all(viewer) => Mark::Never,
            None if self.always(subject) || self.sees_all(viewer) => Mark::Shown,
            None => Mark::None,
        }
    }

    /// The entities never shown to some of `players`, and to whom: no such game may simulate one.
    pub(crate) fn withheld(
        &self,
        players: impl Iterator<Item = PlayerId> + Clone,
    ) -> BTreeMap<EntityId, BTreeSet<PlayerId>> {
        let mut withheld: BTreeMap<EntityId, BTreeSet<PlayerId>> = BTreeMap::new();
        for subject in self.hidden.keys() {
            if let Subject::Entity(id) = subject {
                let from = players
                    .clone()
                    .filter(|viewer| self.of(*viewer, *subject) == Mark::Never);
                withheld.entry(*id).or_default().extend(from);
            }
        }
        for ((viewer, subject), (shown, _)) in &self.shown_to {
            if let (Subject::Entity(id), false) = (subject, shown) {
                withheld.entry(*id).or_default().insert(*viewer);
            }
        }
        withheld
    }

    /// Whether something is hidden or some pair never shown: then a view must be looked at even with an empty
    /// scene.
    pub(crate) fn hides(&self) -> bool {
        !self.hidden.is_empty() || self.shown_to.values().any(|(shown, _)| !shown)
    }

    /// `resource` stopped: its marks go. Whether any went.
    pub(crate) fn stopped(&mut self, resource: &str) -> bool {
        let before = self.clone();
        self.always.retain(|_, by| {
            by.remove(resource);
            !by.is_empty()
        });
        self.hidden.retain(|_, by| {
            by.remove(resource);
            !by.is_empty()
        });
        self.sees_all.retain(|_, by| {
            by.remove(resource);
            !by.is_empty()
        });
        self.shown_to.retain(|_, (_, by)| {
            by.remove(resource);
            !by.is_empty()
        });
        *self != before
    }

    /// Player `id` left: the marks of them and for them go.
    pub(crate) fn left(&mut self, id: PlayerId) {
        let subject = Subject::Player(id);
        self.always.remove(&subject);
        self.hidden.remove(&subject);
        self.sees_all.remove(&id);
        self.shown_to
            .retain(|(viewer, of), _| *viewer != id && *of != subject);
    }

    /// The entities marks name.
    pub(crate) fn entities(&self) -> impl Iterator<Item = EntityId> + '_ {
        let entity = |subject: &Subject| match subject {
            Subject::Entity(id) => Some(*id),
            Subject::Player(_) => None,
        };
        self.always
            .keys()
            .chain(self.hidden.keys())
            .chain(self.shown_to.keys().map(|(_, subject)| subject))
            .filter_map(entity)
    }

    /// The entity `subject` is gone: its marks go.
    pub(crate) fn forget(&mut self, subject: Subject) {
        self.always.remove(&subject);
        self.hidden.remove(&subject);
        self.shown_to.retain(|(_, of), _| *of != subject);
    }
}
