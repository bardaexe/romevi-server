//! The Story Co-op cast decision, made by the server from the host's reports.
//!
//! The host's client used to apply this rule itself (protocol 4). Now it
//! reports only which protagonist it controls (`Control`) and its motion,
//! and this tracker decides:
//!
//! - a report counts only after the same avatar has been controlled for
//!   `CONTROL_SETTLE`, so a cutscene that briefly hands the host the other
//!   protagonist does not reassign the guest;
//! - a protagonist is "demonstrated" once the host has moved it at least
//!   `DEMONSTRATED_MOVE` metres on the ground plane from where control began;
//! - until both protagonists are demonstrated, the guest keeps Jason
//!   (Prologue) or waits (Lucia only); afterwards the guest gets whichever
//!   protagonist the host is not playing.
//!
//! What has been demonstrated lasts for the host's connection: it is reset
//! only when the host joins or leaves, never on a mission change, as the
//! client rule it replaced reset only on a new session.

use std::time::{Duration, Instant};

use darner_session::{Control, StoryCast, StoryCharacter, Transform};

/// Time the host must keep the same avatar before it counts.
pub(super) const CONTROL_SETTLE: Duration = Duration::from_secs(3);
/// Ground-plane distance, in title world units (metres), that proves control.
const DEMONSTRATED_MOVE: f32 = 1.0;

#[derive(Default)]
pub(super) struct CastTracker {
    control: Option<Control>,
    since: Option<Instant>,
    /// The first pose received after the current report began.
    anchor: Option<Transform>,
    /// Jason, then Lucia: whether the host has demonstrated control of each.
    seen: [bool; 2],
}

impl CastTracker {
    /// Record the host's latest report. A repeated report changes nothing,
    /// so a client resending it after a reconnect of its worker is harmless.
    pub(super) fn observe(&mut self, control: Control, now: Instant) {
        if self.control == Some(control) {
            return;
        }
        self.control = Some(control);
        self.since = Some(now);
        self.anchor = None;
    }

    /// Feed one accepted host motion sample. Returns the cast the server
    /// should publish, or None while there is nothing to decide yet.
    pub(super) fn motion(&mut self, pose: Option<Transform>, now: Instant) -> Option<StoryCast> {
        let character = self.control?.character?;
        let pose = pose?;
        let since = self.since?;
        let anchor = *self.anchor.get_or_insert(pose);
        if now.saturating_duration_since(since) < CONTROL_SETTLE {
            return None;
        }
        let [x, y, _] = pose.position();
        let [x0, y0, _] = anchor.position();
        let index = usize::from(character == StoryCharacter::Lucia);
        self.seen[index] |= (x - x0).hypot(y - y0) >= DEMONSTRATED_MOVE;
        Some(match (character, self.seen == [true, true]) {
            (StoryCharacter::Jason, false) => StoryCast::Prologue,
            (StoryCharacter::Lucia, false) => StoryCast::LuciaSolo,
            (StoryCharacter::Jason, true) => StoryCast::Duo,
            (StoryCharacter::Lucia, true) => StoryCast::DuoLuciaHost,
        })
    }

    /// Tests move the start of the current report into the past instead of
    /// sleeping through the settle time.
    #[cfg(test)]
    pub(super) fn rewind(&mut self, by: Duration) {
        if let Some(since) = self.since.as_mut()
            && let Some(earlier) = since.checked_sub(by)
        {
            *since = earlier;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(x: f32) -> Option<Transform> {
        Some(Transform::new([x, 0.0, 0.0], 0.0).expect("finite test pose"))
    }

    fn control(sequence: u32, character: StoryCharacter) -> Control {
        Control {
            sequence,
            character: Some(character),
        }
    }

    #[test]
    fn nothing_is_decided_before_the_avatar_settles() {
        let start = Instant::now();
        let mut tracker = CastTracker::default();
        tracker.observe(control(1, StoryCharacter::Lucia), start);

        assert_eq!(tracker.motion(pose(0.0), start), None);
        assert_eq!(tracker.motion(pose(5.0), start + Duration::from_secs(1)), None);
        assert_eq!(
            tracker.motion(pose(5.0), start + CONTROL_SETTLE),
            Some(StoryCast::LuciaSolo)
        );
    }

    #[test]
    fn the_guest_gets_the_other_protagonist_once_both_were_played() {
        let start = Instant::now();
        let later = start + CONTROL_SETTLE;
        let mut tracker = CastTracker::default();

        tracker.observe(control(1, StoryCharacter::Jason), start);
        tracker.motion(pose(0.0), start);
        assert_eq!(tracker.motion(pose(2.0), later), Some(StoryCast::Prologue));

        tracker.observe(control(2, StoryCharacter::Lucia), later);
        tracker.motion(pose(100.0), later);
        let settled = later + CONTROL_SETTLE;
        assert_eq!(tracker.motion(pose(100.5), settled), Some(StoryCast::LuciaSolo));
        assert_eq!(tracker.motion(pose(102.0), settled), Some(StoryCast::DuoLuciaHost));

        tracker.observe(control(3, StoryCharacter::Jason), settled);
        tracker.motion(pose(0.0), settled);
        assert_eq!(
            tracker.motion(pose(0.0), settled + CONTROL_SETTLE),
            Some(StoryCast::Duo)
        );
    }

    #[test]
    fn a_new_avatar_is_measured_from_its_own_first_pose() {
        // Given: Jason settled without walking, then the title replaced the avatar.
        let start = Instant::now();
        let mut tracker = CastTracker::default();
        tracker.observe(control(1, StoryCharacter::Jason), start);
        tracker.motion(pose(0.0), start);
        tracker.observe(control(2, StoryCharacter::Jason), start + CONTROL_SETTLE);

        // When: the new avatar appears far away and stands still.
        tracker.motion(pose(500.0), start + CONTROL_SETTLE);
        let cast = tracker.motion(pose(500.0), start + CONTROL_SETTLE * 2);

        // Then: the jump between avatars is not counted as walking.
        assert_eq!(cast, Some(StoryCast::Prologue));
        assert_eq!(tracker.seen, [false, false]);
    }

    #[test]
    fn reports_without_a_protagonist_or_pose_decide_nothing() {
        let start = Instant::now();
        let mut tracker = CastTracker::default();
        assert_eq!(tracker.motion(pose(0.0), start), None);
        tracker.observe(
            Control {
                sequence: 1,
                character: None,
            },
            start,
        );
        assert_eq!(tracker.motion(pose(0.0), start + CONTROL_SETTLE), None);
        tracker.observe(control(2, StoryCharacter::Lucia), start);
        assert_eq!(tracker.motion(None, start + CONTROL_SETTLE), None);
    }

    #[test]
    fn a_repeated_report_keeps_the_settle_clock() {
        let start = Instant::now();
        let mut tracker = CastTracker::default();
        tracker.observe(control(1, StoryCharacter::Lucia), start);
        tracker.motion(pose(0.0), start);
        tracker.observe(control(1, StoryCharacter::Lucia), start + Duration::from_secs(2));
        assert_eq!(
            tracker.motion(pose(3.0), start + CONTROL_SETTLE),
            Some(StoryCast::LuciaSolo)
        );
    }
}
