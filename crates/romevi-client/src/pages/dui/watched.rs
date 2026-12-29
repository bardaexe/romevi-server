// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether anybody sees a DUI's page: the host paints one nobody sees about once a second
//! (`romevi_nui::ipc::ToHost::ViewSeen`). A DUI is seen while a frame draws one of its surfaces,
//! and always while it is on a screen of the game's own (the phone's, a model's) or has the
//! player's hands. It counts as unseen only after [`UNSEEN_AFTER`] without being drawn, so a
//! glance away or a frame left out does not slow it, and as seen again at once. The host is told
//! only of a change, and only a host that says it understands the word.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use romevi_nui::ipc::PHONE_VIEW;

use super::{duis, model_screen, phone};

/// How long a DUI is not drawn before the host is told nobody sees it.
const UNSEEN_AFTER: Duration = Duration::from_secs(2);

/// What the host was told of whether a DUI is seen, and when it last was.
#[derive(Debug)]
pub(super) struct Watched {
    /// When it was last seen; none since the host was last told of the view.
    last_shown: Option<Instant>,
    /// What the host believes: seen (as every view starts), or not.
    told: bool,
    /// A frame drew one of its surfaces since the last tick (the drawing thread says so).
    pub(super) drawn: bool,
}

impl Default for Watched {
    fn default() -> Self {
        Self {
            last_shown: None,
            told: true,
            drawn: false,
        }
    }
}

impl Watched {
    /// At `now` it `shows` (a frame drew it) or not, or is to count as seen whatever (`always`):
    /// whether the host is to be told it is seen now (`Some(true)`) or not (`Some(false)`).
    pub(super) fn step(&mut self, shows: bool, always: bool, now: Instant) -> Option<bool> {
        if shows || always {
            self.last_shown = Some(now);
            return (!std::mem::replace(&mut self.told, true)).then_some(true);
        }
        let since = *self.last_shown.get_or_insert(now);
        let long = now.saturating_duration_since(since) >= UNSEEN_AFTER;
        (self.told && long).then(|| {
            self.told = false;
            false
        })
    }

    /// The view was sent to a host again (a new one, or one started again): it starts seen there.
    pub(super) fn resent(&mut self) {
        self.told = true;
        self.last_shown = None;
    }
}

/// DUI `id` was sent to the host again ([`super::view`]).
pub(crate) fn resent(id: u32) {
    if let Some(dui) = duis().get_mut(&id) {
        dui.watched.resent();
    }
}

/// What the host believes of DUI `id` now, for its word: none for a DUI gone.
pub(crate) fn told(id: u32) -> Option<bool> {
    duis().get(&id).map(|dui| dui.watched.told)
}

/// The DUIs that count as seen whatever: the phone's app and the DUI on the phone's screen, those
/// claimed for models' screens and the one with the player's hands. With a host that does not
/// understand the word, every DUI.
fn always_seen() -> Option<BTreeSet<u32>> {
    if !crate::pages::host::hears_views_seen() {
        return None;
    }
    let mut always = model_screen::claimed();
    always.extend([PHONE_VIEW, phone::on_phone_id()]);
    always.extend(crate::pages::host::focused_view());
    Some(always)
}

/// The framework's tick: each DUI's step, and the host told of each change.
pub(super) fn tick(now: Instant) {
    let always = always_seen();
    let changed: Vec<u32> = duis()
        .iter_mut()
        .filter(|(_, dui)| !dui.held)
        .filter_map(|(id, dui)| {
            let shows = std::mem::take(&mut dui.watched.drawn);
            let always = always.as_ref().is_none_or(|always| always.contains(id));
            dui.watched.step(shows, always, now).map(|_| *id)
        })
        .collect();
    for id in changed {
        crate::pages::host::view_seen(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_told_while_it_is_seen_and_unseen_once_after_a_while() {
        let start = Instant::now();
        let mut watched = Watched::default();
        assert_eq!(watched.step(true, false, start), None);
        let short = UNSEEN_AFTER - Duration::from_millis(1);
        assert_eq!(watched.step(false, false, start + short), None);
        assert_eq!(
            watched.step(false, false, start + UNSEEN_AFTER),
            Some(false)
        );
        assert_eq!(watched.step(false, false, start + UNSEEN_AFTER * 5), None);
    }

    #[test]
    fn it_is_seen_again_at_once_and_a_glance_away_starts_over() {
        let start = Instant::now();
        let mut watched = Watched::default();
        assert_eq!(watched.step(false, false, start), None);
        assert_eq!(
            watched.step(false, false, start + UNSEEN_AFTER),
            Some(false)
        );
        let back = start + UNSEEN_AFTER * 2;
        assert_eq!(watched.step(true, false, back), Some(true));
        assert_eq!(watched.step(true, false, back), None);
        // Not drawn for a moment less than the while: nothing.
        let short = UNSEEN_AFTER - Duration::from_millis(1);
        assert_eq!(watched.step(false, false, back + short), None);
        assert_eq!(watched.step(true, false, back + short), None);
    }

    #[test]
    fn what_is_always_seen_is_never_unseen() {
        let start = Instant::now();
        let mut watched = Watched::default();
        for second in 0..10 {
            let now = start + Duration::from_secs(second);
            assert_eq!(watched.step(false, true, now), None);
        }
    }

    #[test]
    fn a_view_sent_again_starts_seen_and_its_while_starts_over() {
        let start = Instant::now();
        let mut watched = Watched::default();
        watched.step(false, false, start);
        assert_eq!(
            watched.step(false, false, start + UNSEEN_AFTER),
            Some(false)
        );
        let again = start + UNSEEN_AFTER * 2;
        watched.resent();
        assert_eq!(watched.step(false, false, again), None);
        let unseen = again + UNSEEN_AFTER;
        assert_eq!(watched.step(false, false, unseen), Some(false));
        assert_eq!(watched.step(true, false, unseen), Some(true));
    }
}
