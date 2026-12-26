// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whose face plays which talking clip, and when the next one is due. The game cannot be asked
//! whether a face clip still plays (`IS_ENTITY_PLAYING_ANIM` does not see them), so each turn
//! is kept by time: a clip's length from when it started.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::PlayerId;

/// The game's dictionary of face clips laid over a face's moods.
pub(super) const DICTIONARY: &str = "face@face_human@gen_male@moods@layering";

/// The game's talking clips in that dictionary, in the order they are played, each with how
/// long it runs (measured in the game). A clip ends by itself and gives the face back.
pub(super) const CLIPS: [(&str, Duration); 3] = [
    ("gm_talking_01_m", Duration::from_millis(3750)),
    ("gm_talking_02_m", Duration::from_millis(3000)),
    ("gm_talking_03_m", Duration::from_millis(1330)),
];

/// How long before a clip ends the next one starts, so the mouth does not rest between them.
pub(super) const EARLY: Duration = Duration::from_millis(100);

/// Whose face talks: the local player's own ped or another player's stand-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Who {
    Me,
    Other(PlayerId),
}

/// The clip a face plays now, and until when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Playing {
    until: Instant,
    clip: usize,
}

/// The clips due at `now` for `talkers` (an index of [`CLIPS`] each): who stopped talking is
/// forgotten (and starts from the first clip again), a talker with no clip or one that ends
/// within [`EARLY`] gets the clip after their last. What is due is recorded as playing.
pub(super) fn due(
    playing: &mut BTreeMap<Who, Playing>,
    talkers: &[Who],
    now: Instant,
) -> Vec<(Who, usize)> {
    playing.retain(|who, _| talkers.contains(who));
    let mut due = Vec::new();
    for who in talkers {
        let clip = match playing.get(who) {
            None => 0,
            Some(last) if last.until.saturating_duration_since(now) <= EARLY => {
                (last.clip + 1) % CLIPS.len()
            }
            Some(_) => continue,
        };
        let until = now + CLIPS[clip].1;
        playing.insert(*who, Playing { until, clip });
        due.push((*who, clip));
    }
    due
}

#[cfg(test)]
mod tests {
    use super::*;

    const OTHER: Who = Who::Other(PlayerId::new(7));

    #[test]
    fn a_talker_gets_the_three_clips_in_turn_each_just_before_the_last_ends() {
        let start = Instant::now();
        let mut playing = BTreeMap::new();
        assert_eq!(due(&mut playing, &[OTHER], start), [(OTHER, 0)]);
        let mut at = start;
        for clip in [1, 2, 0, 1] {
            let last = (clip + CLIPS.len() - 1) % CLIPS.len();
            let ends = at + CLIPS[last].1;
            // Not yet: more than EARLY before the end.
            let before = ends - EARLY - Duration::from_millis(1);
            assert!(due(&mut playing, &[OTHER], before).is_empty());
            at = ends - EARLY;
            assert_eq!(due(&mut playing, &[OTHER], at), [(OTHER, clip)]);
        }
    }

    #[test]
    fn nothing_new_starts_while_a_clip_runs() {
        let start = Instant::now();
        let mut playing = BTreeMap::new();
        due(&mut playing, &[Who::Me], start);
        for millis in [0, 16, 1000, 3000, 3600] {
            let now = start + Duration::from_millis(millis);
            assert!(due(&mut playing, &[Who::Me], now).is_empty(), "{millis}");
        }
    }

    #[test]
    fn who_stops_talking_gets_nothing_new_and_starts_from_the_first_clip_again() {
        let start = Instant::now();
        let mut playing = BTreeMap::new();
        due(&mut playing, &[OTHER], start);
        let second = start + CLIPS[0].1;
        assert_eq!(due(&mut playing, &[OTHER], second), [(OTHER, 1)]);
        let quiet = second + Duration::from_secs(10);
        assert!(due(&mut playing, &[], quiet).is_empty());
        assert!(playing.is_empty());
        let again = quiet + Duration::from_secs(1);
        assert_eq!(due(&mut playing, &[OTHER], again), [(OTHER, 0)]);
    }

    #[test]
    fn nobody_talking_plays_nothing() {
        let mut playing = BTreeMap::new();
        assert!(due(&mut playing, &[], Instant::now()).is_empty());
        assert!(playing.is_empty());
    }

    #[test]
    fn my_face_and_another_players_run_apart() {
        let start = Instant::now();
        let mut playing = BTreeMap::new();
        assert_eq!(due(&mut playing, &[Who::Me], start), [(Who::Me, 0)]);
        let later = start + Duration::from_secs(2);
        // The other starts their first clip while mine still runs.
        assert_eq!(
            due(&mut playing, &[Who::Me, OTHER, OTHER], later),
            [(OTHER, 0)]
        );
        // Mine goes on to its second; theirs still runs.
        let mine_ends = start + CLIPS[0].1;
        assert_eq!(
            due(&mut playing, &[Who::Me, OTHER], mine_ends),
            [(Who::Me, 1)]
        );
        // I stop: theirs goes on as it was.
        let theirs_ends = later + CLIPS[0].1;
        assert_eq!(due(&mut playing, &[OTHER], theirs_ends), [(OTHER, 1)]);
    }
}
