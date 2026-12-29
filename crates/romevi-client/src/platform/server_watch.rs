// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether the server is still heard from, told apart from the session thread's own word.
//!
//! The session thread says when something of the server's came ([`ServerWatch::heard`]); the game's
//! frame looks ([`ServerWatch::look`]). When nothing came for [`SILENT_AFTER`] the connection counts
//! as lost from that look on, whatever became of the thread: it may wait on a server that is gone,
//! be stuck, or have ended. When the thread finds the connection lost first, it says so
//! ([`ServerWatch::returning`]) and works on getting back; the same time counts for both. When that time
//! is over it stops trying ([`ServerWatch::gave_up`]) and waits for the player's word
//! ([`ServerWatch::again`]).

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Nothing of the server's for this long: the connection is lost. A server answers every sync,
/// several a second; this is above one request that waits its whole time for an answer
/// ([`romevi_session::FRAME_TIMEOUT`]) and the hitches after it.
pub(crate) const SILENT_AFTER: Duration = Duration::from_secs(8);
/// Looks farther apart than this: the game itself stood still (a load, a PC that slept), and the
/// session thread with it, so that time does not count as the server's silence.
const STOOD_STILL: Duration = Duration::from_secs(1);

/// The connection is lost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Loss {
    /// From when the time to get back counts.
    pub(crate) since: Instant,
    /// The session thread is trying to get back on.
    pub(crate) returning: bool,
    /// It stopped trying, for this reason, until the player says otherwise.
    pub(crate) gave_up: Option<String>,
}

#[derive(Debug, Default)]
struct Watch {
    /// When something of the server's last came; none while the game has no seat.
    heard: Option<Instant>,
    looked: Option<Instant>,
    lost: Option<Instant>,
    returning: bool,
    gave_up: Option<String>,
}

/// One session's watch, shared by its thread, the frame and the launcher's line.
#[derive(Debug, Default)]
pub(crate) struct ServerWatch(Mutex<Watch>);

impl ServerWatch {
    fn lock(&self) -> MutexGuard<'_, Watch> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Something of the server's came at `now` (the first time: the seat was taken).
    pub(crate) fn heard(&self, now: Instant) {
        let mut watch = self.lock();
        watch.heard = Some(now);
        if !watch.returning && watch.lost.take().is_some() {
            tracing::info!("the server is heard from again");
        }
    }

    /// The session thread found the connection lost at `now` and tries to get back on: from when
    /// its time counts, which is earlier when the silence was noticed first.
    pub(crate) fn returning(&self, now: Instant) -> Instant {
        let mut watch = self.lock();
        watch.returning = true;
        *watch.lost.get_or_insert(now)
    }

    /// The server held the way back for `held`: that time does not count.
    pub(crate) fn paused(&self, held: Duration) {
        if let Some(lost) = self.lock().lost.as_mut() {
            *lost += held;
        }
    }

    /// The session thread stopped trying to get back, for `reason`.
    pub(crate) fn gave_up(&self, reason: String) {
        self.lock().gave_up = Some(reason);
    }

    /// The player wants it tried again at `now`: the time counts anew.
    pub(crate) fn again(&self, now: Instant) {
        let mut watch = self.lock();
        if watch.gave_up.take().is_some() {
            watch.lost = Some(now);
        }
    }

    /// Whether the session thread waits for the player's word.
    pub(crate) fn has_given_up(&self) -> bool {
        self.lock().gave_up.is_some()
    }

    /// Back on the server at `now`.
    pub(crate) fn back(&self, now: Instant) {
        *self.lock() = Watch {
            heard: Some(now),
            ..Watch::default()
        };
    }

    /// The session is over: there is no server to hear from.
    pub(crate) fn over(&self) {
        *self.lock() = Watch::default();
    }

    /// Once a frame: the loss there is at `now`, a new silence noticed.
    pub(crate) fn look(&self, now: Instant) -> Option<Loss> {
        let mut watch = self.lock();
        let since_look = watch.looked.replace(now).map_or(Duration::ZERO, |looked| {
            now.saturating_duration_since(looked)
        });
        if since_look > STOOD_STILL
            && let Some(heard) = watch.heard
        {
            watch.heard = Some((heard + since_look).min(now));
        }
        if watch.lost.is_none() && watch.silent(now) {
            tracing::warn!(
                "nothing came from the server for {} s: the connection counts as lost",
                SILENT_AFTER.as_secs()
            );
            watch.lost = Some(now);
        }
        watch.loss()
    }

    /// The loss there is, as last looked at.
    pub(crate) fn loss(&self) -> Option<Loss> {
        self.lock().loss()
    }
}

impl Watch {
    fn silent(&self, now: Instant) -> bool {
        self.heard
            .is_some_and(|heard| now.saturating_duration_since(heard) >= SILENT_AFTER)
    }

    fn loss(&self) -> Option<Loss> {
        self.lost.map(|since| Loss {
            since,
            returning: self.returning,
            gave_up: self.gave_up.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame, for the looks of a test.
    const FRAME: Duration = Duration::from_millis(100);

    /// The frame's looks from `from` until `until`: when the loss was first seen.
    fn looks(watch: &ServerWatch, from: Instant, until: Instant) -> Option<Instant> {
        let mut now = from;
        while now <= until {
            if watch.look(now).is_some() {
                return Some(now);
            }
            now += FRAME;
        }
        None
    }

    #[test]
    fn a_session_thread_that_hangs_is_noticed_by_the_frame_alone() {
        let watch = ServerWatch::default();
        let start = Instant::now();
        assert_eq!(
            looks(&watch, start, start + SILENT_AFTER * 2),
            None,
            "no seat yet"
        );
        let seated = start + SILENT_AFTER * 2;
        watch.heard(seated);
        // The thread says nothing more, ever.
        let noticed = looks(&watch, seated, seated + SILENT_AFTER * 2);
        assert_eq!(noticed, Some(seated + SILENT_AFTER));
        let since = seated + SILENT_AFTER;
        assert_eq!(
            watch.look(since + FRAME),
            Some(Loss {
                since,
                returning: false,
                gave_up: None,
            })
        );
    }

    #[test]
    fn a_server_heard_again_ends_the_loss() {
        let watch = ServerWatch::default();
        let start = Instant::now();
        watch.heard(start);
        let lost = looks(&watch, start, start + SILENT_AFTER).expect("lost");
        watch.heard(lost + FRAME);
        assert_eq!(watch.look(lost + FRAME), None);
    }

    #[test]
    fn a_game_that_stood_still_does_not_blame_the_server() {
        let watch = ServerWatch::default();
        let start = Instant::now();
        watch.heard(start);
        assert_eq!(watch.look(start), None);
        // A long load: no frame, and the next one comes before the session thread's next word.
        let loaded = start + SILENT_AFTER * 3;
        assert_eq!(watch.look(loaded), None);
        // Silence from there on still counts.
        assert_eq!(
            looks(&watch, loaded, loaded + SILENT_AFTER * 2),
            Some(loaded + SILENT_AFTER)
        );
    }

    #[test]
    fn the_way_back_counts_from_the_silence_noticed_first() {
        let watch = ServerWatch::default();
        let start = Instant::now();
        watch.heard(start);
        let lost = looks(&watch, start, start + SILENT_AFTER).expect("lost");
        assert_eq!(watch.returning(lost + FRAME * 5), lost);
        // A hold of the server's moves it on, and nothing but being back ends it.
        watch.paused(SILENT_AFTER);
        watch.heard(lost + FRAME * 6);
        let loss = watch.loss().expect("still on the way back");
        assert_eq!((loss.since, loss.returning), (lost + SILENT_AFTER, true));
        watch.back(lost + FRAME * 7);
        assert_eq!(watch.look(lost + FRAME * 7), None);
        // The thread found it first: from its own word.
        assert_eq!(watch.returning(lost + FRAME * 8), lost + FRAME * 8);
        watch.over();
        assert_eq!(looks(&watch, lost, lost + SILENT_AFTER * 2), None);
    }

    #[test]
    fn who_gave_up_waits_for_the_player_and_then_has_the_whole_time_again() {
        let watch = ServerWatch::default();
        let start = Instant::now();
        watch.heard(start);
        assert_eq!(watch.returning(start), start);
        // Said without a reason to: nothing changes.
        watch.again(start + FRAME);
        assert_eq!(watch.loss().unwrap().since, start);
        watch.gave_up("The server is gone.".to_owned());
        assert!(watch.has_given_up());
        let loss = watch.loss().unwrap();
        assert_eq!(loss.gave_up.as_deref(), Some("The server is gone."));
        let later = start + Duration::from_secs(300);
        watch.again(later);
        let loss = watch.loss().unwrap();
        assert_eq!(
            (loss.since, loss.returning, loss.gave_up),
            (later, true, None)
        );
        watch.back(later);
        assert_eq!(watch.loss(), None);
    }
}
