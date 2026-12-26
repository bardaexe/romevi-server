// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who came into each player's view and who left it, for `Player.OnSightGained` and
//! `Player.OnSightLost`: each look is compared with the one before. Players only; an entity is
//! asked about with `player:CanSee`.
//!
//! A pair that came and went between two looks is not told, and a player who left the server is
//! forgotten without a word (`Player.OnLeft` is heard instead). Pure: no clock, no locks; the
//! host looks every [`SIGHT_EVERY`].
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use romevi_session::PlayerId;

/// How often the resources' host looks at who each player's game is shown, while a running
/// resource listens to `Player.OnSightGained` or `Player.OnSightLost`.
pub(crate) const SIGHT_EVERY: Duration = Duration::from_millis(250);

/// The hook a player who came into view is told with.
pub(crate) const GAINED: &str = "Player.OnSightGained";
/// The hook a player who left the view is told with.
pub(crate) const LOST: &str = "Player.OnSightLost";

/// Who each player's game was shown at the last look.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    seen: BTreeMap<PlayerId, BTreeSet<PlayerId>>,
}

/// One player who came into another's view, or left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) viewer: PlayerId,
    pub(crate) target: PlayerId,
    /// Came into view (`Player.OnSightGained`), or left it (`Player.OnSightLost`).
    pub(crate) gained: bool,
}

impl Change {
    /// The hook's id and its arguments, as `Runtime::fire` takes them.
    pub(crate) fn hook(&self) -> (&'static str, Vec<serde_json::Value>) {
        let hook = if self.gained { GAINED } else { LOST };
        (
            hook,
            vec![
                serde_json::json!(self.viewer.get()),
                serde_json::json!(self.target.get()),
            ],
        )
    }
}

impl Watch {
    /// Who each player's game is shown now, by viewer; the keys are the players on the server.
    /// What changed since the last look: every loss first, then every gain, each by viewer and
    /// then by target. Viewers and targets no longer among the keys are forgotten without a
    /// change, and a viewer is never its own target.
    pub(crate) fn look(&mut self, shown: &BTreeMap<PlayerId, BTreeSet<PlayerId>>) -> Vec<Change> {
        let now: BTreeMap<PlayerId, BTreeSet<PlayerId>> = shown
            .iter()
            .map(|(viewer, targets)| (*viewer, Self::targets(*viewer, targets, shown)))
            .collect();
        let empty = BTreeSet::new();
        let mut lost = Vec::new();
        let mut gained = Vec::new();
        for (viewer, targets) in &now {
            let before = self.seen.get(viewer).unwrap_or(&empty);
            lost.extend(
                before
                    .difference(targets)
                    .filter(|target| now.contains_key(target))
                    .map(|target| Change {
                        viewer: *viewer,
                        target: *target,
                        gained: false,
                    }),
            );
            gained.extend(targets.difference(before).map(|target| Change {
                viewer: *viewer,
                target: *target,
                gained: true,
            }));
        }
        self.seen = now;
        lost.extend(gained);
        lost
    }

    /// Of what `viewer`'s game is shown, the other players on the server.
    fn targets(
        viewer: PlayerId,
        targets: &BTreeSet<PlayerId>,
        shown: &BTreeMap<PlayerId, BTreeSet<PlayerId>>,
    ) -> BTreeSet<PlayerId> {
        targets
            .iter()
            .copied()
            .filter(|target| *target != viewer && shown.contains_key(target))
            .collect()
    }
}
