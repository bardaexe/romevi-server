//! Motion checks for each member, and what each member is sent.
//!
//! The client shows exactly the players it is sent with a pose. The server:
//!
//! - checks each member's own motion against the last accepted pose, using
//!   the server's receive time: a move faster than `MAX_SPEED` or a height
//!   outside `HEIGHT` is not stored. The owner is never corrected (its title
//!   runs its own avatar, and a correction would fight it); if its samples
//!   keep failing for `RESYNC_AFTER`, the next one is taken as a new start,
//!   because the title most likely teleported it (a load, a cutscene, a
//!   taxi);
//! - sends other players' motion only to a member whose title has reported
//!   the current world as loaded (`LOADED <epoch>`), and only for players
//!   within `INTEREST_RADIUS` of that member's own last pose. Players outside
//!   it are still listed, without motion, so the client retires their
//!   replicas.
//!
//! - drops a ride or a combat state it does not believe from a pose
//!   ([`sanitize`]): a vehicle far from its rider, an aim point out of reach;
//! - keeps of a member's `NEARBY` report only the hostiles near that member
//!   ([`nearby`]), each with a pose it believes, and forwards them for
//!   [`NEARBY_FRESH`] after the report.
//!
//! The limits are placeholders chosen to be generous, not values measured
//! in play; tuning them from real sessions (vehicles, aircraft, the map's
//! real height range) is server-only work.

use std::time::{Duration, Instant};

use romevi_session::{Hostile, MAX_HOSTILES, Transform};

/// Metres per second; faster than any vehicle should move between samples.
pub(crate) const MAX_SPEED: f32 = 150.0;
/// Height range, in metres, a pose may have.
pub(crate) const HEIGHT: std::ops::RangeInclusive<f32> = -1000.0..=10_000.0;
/// Samples arrive about every 50 ms; a shorter gap is measured as this long,
/// so a burst after a stall is not mistaken for a jump.
const MIN_INTERVAL: Duration = Duration::from_millis(50);
/// A silent Roleplay peer cannot bank arbitrary travel time. Beyond this
/// receive gap, a far-away sample requires a server-authorized destination.
const MAX_ROLEPLAY_INTERVAL:Duration=Duration::from_secs(3);
/// How long failing samples are refused before the next one is a new start.
pub(crate) const RESYNC_AFTER: Duration = Duration::from_secs(2);
/// The distance at which a client still shows another player (the radius
/// the client used itself before the server chose).
pub(crate) const INTEREST_RADIUS: f32 = 96.0;
/// How far from the player its vehicle's own position may be (the seat
/// is some metres from the vehicle's middle in a long one).
pub(crate) const RIDE_SLACK: f32 = 15.0;
/// How far from the player the point it aims at may be.
pub(crate) const AIM_REACH: f32 = 500.0;
/// How far from the reporting player a hostile may be.
pub(crate) const REPORT_RADIUS: f32 = 150.0;
/// How long a `NEARBY` report is forwarded without a newer one.
pub(crate) const NEARBY_FRESH: Duration = Duration::from_secs(2);

#[derive(Debug, Default)]
pub(crate) struct MotionCheck {
    last: Option<(Transform, Instant)>,
    failing_since: Option<Instant>,
    /// Samples refused for this member, for diagnostics.
    pub(crate) refused: u64,
}

impl MotionCheck {
    /// Whether to store this sample. A sample without a pose (the avatar is
    /// loading or gone) is always stored, and the next pose starts afresh.
    pub(crate) fn accept(&mut self, pose: Option<Transform>, now: Instant) -> bool {
        self.accept_policy(pose, now, true)
    }

    /// Roleplay has server-authorized spawn/teleport resets. A missing client
    /// pose cannot erase that baseline, and repeated implausible samples do
    /// not gain Story's automatic load/cutscene resynchronization exception.
    pub(crate) fn accept_roleplay(&mut self, pose: Option<Transform>, now: Instant) -> bool {
        self.accept_policy(pose, now, false)
    }

    /// Seed the precise server-selected destination so the next client sample
    /// cannot choose an unrelated location after an authorized teleport.
    pub(crate) fn authorize_teleport(&mut self, pose: Transform, now: Instant) -> bool {
        if !HEIGHT.contains(&pose.position()[2]) { return false; }
        self.last = Some((pose,now));
        self.failing_since = None;
        true
    }

    fn accept_policy(&mut self, pose: Option<Transform>, now: Instant, story_resync: bool) -> bool {
        let Some(pose) = pose else {
            if story_resync { self.restart(); }
            return true;
        };
        if !HEIGHT.contains(&pose.position()[2]) {
            self.refused = self.refused.saturating_add(1);
            return false;
        }
        let plausible = self.last.is_none_or(|(last, at)| {
            let elapsed = now.saturating_duration_since(at).max(MIN_INTERVAL);
            let elapsed=if story_resync{elapsed}else{elapsed.min(MAX_ROLEPLAY_INTERVAL)};
            distance(last, pose) <= MAX_SPEED * elapsed.as_secs_f32()
        });
        let resync = story_resync && self
            .failing_since
            .is_some_and(|since| now.saturating_duration_since(since) >= RESYNC_AFTER);
        if plausible || resync {
            self.last = Some((pose, now));
            self.failing_since = None;
            true
        } else {
            self.failing_since.get_or_insert(now);
            self.refused = self.refused.saturating_add(1);
            false
        }
    }

    /// Forget the last pose only after a server-authorized world reset, spawn
    /// or teleport. Never call this because a client merely reports no pose.
    pub(crate) fn restart(&mut self) {
        self.last = None;
        self.failing_since = None;
    }
}

/// The pose without a ride or combat state the server does not believe.
pub(crate) fn sanitize(pose: Transform) -> Transform {
    let at = pose.position();
    let ride = pose.ride().filter(|ride| between(at, ride.position) <= RIDE_SLACK);
    let combat = pose
        .combat()
        .map(|combat| romevi_session::Combat {
            aim: combat.aim.filter(|aim| between(at, *aim) <= AIM_REACH),
            ..combat
        });
    // Both were checked well formed when parsed; filtering keeps them so.
    pose.with_ride(ride).and_then(|pose| pose.with_combat(combat)).unwrap_or(pose)
}

/// The hostiles of a report from a member at `reporter` that the server
/// forwards: near the reporter, within the map's heights, one per id, each
/// with its pose sanitised, at most `MAX_HOSTILES`.
pub(crate) fn nearby(reporter: Transform, reported: Vec<Hostile>) -> Vec<Hostile> {
    let mut kept: Vec<Hostile> = Vec::new();
    for hostile in reported {
        let pose = hostile.transform;
        if distance(reporter, pose) > REPORT_RADIUS
            || !HEIGHT.contains(&pose.position()[2])
            || kept.iter().any(|other| other.id == hostile.id)
        {
            continue;
        }
        kept.push(Hostile { transform: sanitize(pose), ..hostile });
        if kept.len() == MAX_HOSTILES {
            break;
        }
    }
    kept
}

fn between(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

pub(crate) fn distance(a: Transform, b: Transform) -> f32 {
    let [x, y, z] = a.position();
    let [bx, by, bz] = b.position();
    ((x - bx).powi(2) + (y - by).powi(2) + (z - bz).powi(2)).sqrt()
}

/// Whether a member at `viewer` is sent the motion of a player at `other`.
pub(crate) fn within_interest(viewer: Transform, other: Transform) -> bool {
    distance(viewer, other) <= INTEREST_RADIUS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, z: f32) -> Option<Transform> {
        Some(Transform::new([x, 0.0, z], 0.0).expect("finite pose"))
    }

    #[test]
    fn walking_and_driving_pass_and_a_jump_is_refused() {
        let start = Instant::now();
        let second = Duration::from_secs(1);
        let mut check = MotionCheck::default();
        assert!(check.accept(at(0.0, 0.0), start));
        assert!(check.accept(at(5.0, 0.0), start + second));
        assert!(check.accept(at(100.0, 0.0), start + second * 2));
        assert!(!check.accept(at(1000.0, 0.0), start + second * 3));
        assert_eq!(check.refused, 1);
        // The next plausible sample is measured from the last accepted one.
        assert!(check.accept(at(110.0, 0.0), start + second * 3));
    }

    #[test]
    fn a_teleport_is_accepted_after_the_resync_time_or_a_reload() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(check.accept(at(0.0, 0.0), start));
        assert!(!check.accept(at(5000.0, 0.0), start + Duration::from_millis(50)));
        assert!(!check.accept(at(5000.0, 0.0), start + Duration::from_secs(1)));
        assert!(check.accept(at(5000.0, 0.0), start + RESYNC_AFTER + Duration::from_millis(50)));
        assert!(check.accept(at(5001.0, 0.0), start + RESYNC_AFTER + Duration::from_millis(100)));

        assert!(check.accept(None, start + Duration::from_secs(5)));
        assert!(check.accept(at(-3000.0, 0.0), start + Duration::from_secs(5)));
    }

    #[test]
    fn heights_outside_the_map_are_never_stored() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(!check.accept(at(0.0, -5000.0), start));
        assert!(!check.accept(at(0.0, 20_000.0), start + RESYNC_AFTER * 2));
        assert!(check.accept(at(0.0, 300.0), start + RESYNC_AFTER * 3));
    }

    #[test]
    fn roleplay_repeated_jumps_do_not_receive_story_resync() {
        // Given a server-accepted Roleplay origin and repeated implausible movement.
        let start = Instant::now(); let mut check = MotionCheck::default();
        assert!(check.accept_roleplay(at(0.0,0.0),start));
        assert!(!check.accept_roleplay(at(5000.0,0.0),start+Duration::from_millis(50)));
        // When Story's resync deadline has elapsed, then Roleplay still refuses the jump.
        assert!(!check.accept_roleplay(at(5000.0,0.0),start+RESYNC_AFTER+Duration::from_millis(50)));
        assert_eq!(check.refused,2);
    }

    #[test]
    fn roleplay_missing_pose_does_not_erase_the_authority_baseline() {
        // Given an accepted origin followed by a client reporting no pose.
        let start = Instant::now(); let mut check = MotionCheck::default();
        assert!(check.accept_roleplay(at(0.0,0.0),start));
        assert!(check.accept_roleplay(None,start+Duration::from_millis(50)));
        // When the client reappears across the map, then the original baseline still refuses it.
        assert!(!check.accept_roleplay(at(5000.0,0.0),start+Duration::from_millis(100)));
    }

    #[test]
    fn roleplay_silence_cannot_accumulate_an_unbounded_teleport_allowance(){
        // Given a server-authorized origin and no newer accepted movement.
        let start=Instant::now();let mut check=MotionCheck::default();
        assert!(check.authorize_teleport(at(0.0,0.0).unwrap(),start));
        // When the peer withholds reports then supplies a distant position.
        assert!(check.accept_roleplay(None,start+Duration::from_secs(30)));
        // Then elapsed silence cannot authorize a cross-map teleport.
        assert!(!check.accept_roleplay(at(5000.0,0.0),start+Duration::from_secs(60)));
    }

    #[test]
    fn roleplay_authorized_teleport_can_establish_a_new_baseline() {
        // Given a previous pose and an explicit server-authorized reset.
        let start = Instant::now(); let mut check = MotionCheck::default();
        assert!(check.accept_roleplay(at(0.0,0.0),start));
        // When the server installs its teleport destination, then nearby later movement is accepted.
        assert!(check.authorize_teleport(at(5000.0,0.0).unwrap(),start+Duration::from_millis(50)));
        assert!(check.accept_roleplay(at(5001.0,0.0),start+Duration::from_millis(100)));
        assert_eq!(check.refused,0);
    }

    #[test]
    fn authorized_destination_does_not_authorize_an_unrelated_client_jump() {
        // Given a server-selected teleport destination.
        let start = Instant::now(); let mut check = MotionCheck::default();
        assert!(check.authorize_teleport(at(5000.0,0.0).unwrap(),start));
        // When the next client sample selects another location, then it is refused against that destination.
        assert!(!check.accept_roleplay(at(-5000.0,0.0),start+Duration::from_millis(50)));
    }

    #[test]
    fn roleplay_bursts_and_receive_delay_retain_generous_movement_allowance() {
        // Given a valid origin, the same receive-time floor and delayed-arrival budget as Story.
        let start = Instant::now(); let mut check = MotionCheck::default();
        assert!(check.accept_roleplay(at(0.0,0.0),start));
        // When plausible samples arrive in a burst then after delay, neither is labelled a refusal.
        assert!(check.accept_roleplay(at(5.0,0.0),start));
        assert!(check.accept_roleplay(at(105.0,0.0),start+Duration::from_secs(1)));
        assert_eq!(check.refused,0);
    }

    #[test]
    fn a_far_vehicle_or_aim_point_is_dropped_and_the_pose_kept() {
        use romevi_session::{Combat, Ride};
        let ride = Ride { model: 7, seat: -1, position: [3.0, 0.0, 0.0], rotation: [0.0; 3], velocity: [0.0; 3] };
        let combat = Combat { wanted: 2, weapon: 9, health: 100, aim: Some([40.0, 0.0, 0.0]) };
        let pose = at(0.0, 0.0).unwrap().with_ride(Some(ride)).unwrap().with_combat(Some(combat)).unwrap();
        assert_eq!(sanitize(pose), pose);
        let far = pose
            .with_ride(Some(Ride { position: [RIDE_SLACK + 1.0, 0.0, 0.0], ..ride }))
            .unwrap()
            .with_combat(Some(Combat { aim: Some([AIM_REACH + 1.0, 0.0, 0.0]), ..combat }))
            .unwrap();
        let kept = sanitize(far);
        assert_eq!(kept.position(), far.position());
        assert_eq!(kept.ride(), None);
        assert_eq!(kept.combat(), Some(Combat { aim: None, ..combat }));
    }

    #[test]
    fn a_report_keeps_only_hostiles_near_the_reporter_once_each() {
        let hostile = |id: u32, x: f32| Hostile { id, model: 0xc0, transform: at(x, 0.0).unwrap() };
        let reporter = at(0.0, 0.0).unwrap();
        let mut report = vec![hostile(1, 10.0), hostile(1, 11.0), hostile(2, REPORT_RADIUS + 1.0), hostile(3, -20.0)];
        report.extend((10..30).map(|id| hostile(id, 1.0)));
        let kept = nearby(reporter, report);
        assert_eq!(kept.len(), MAX_HOSTILES);
        assert_eq!((kept[0].id, kept[0].transform.position()[0]), (1, 10.0));
        assert_eq!(kept[1].id, 3);
        assert!(kept.iter().all(|h| h.id != 2));
    }

    #[test]
    fn interest_is_a_sphere_around_the_viewer() {
        let viewer = at(0.0, 0.0).expect("pose");
        assert!(within_interest(viewer, at(INTEREST_RADIUS, 0.0).expect("pose")));
        assert!(!within_interest(viewer, at(60.0, 80.0).expect("pose")));
    }
}
