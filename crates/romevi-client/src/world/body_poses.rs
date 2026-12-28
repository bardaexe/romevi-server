// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Other players' bodies as their own games drew them (`romevi_session::body_pose`).
//!
//! Each frame, in a server's world (its `features` order came) while the game's pose hooks are in
//! place (`romevi_game::pose`): the local player's body is read and its pose
//! made ready for the session thread at most every [`SEND_EVERY`], while another player is within
//! [`AUDIENCE`] ([`send`]); the poses that came are kept, and each stand-in is given its
//! player's at that player's delay, as the hooks write it into the body the game builds
//! ([`show`]). The clips each body plays always go with it.
//!
//! The session thread sends the newest pose with its sync ([`outgoing`]) and hands over what
//! came ([`arrived`]); nothing else crosses.
//!
//! A stand-in the game is showing a hit on is left to the game for [`HIT_HOLD`], and comes back
//! to its player's pose over [`HIT_RETURN`]: the flinch is the game's ([`hit`]). So is a stand-in
//! on the game's own way into a vehicle's seat or out of it (`world/vehicles`): its pose comes
//! back over [`HIT_RETURN`] once the way is over ([`with_ways`]), since the game's way moves the
//! body itself.

mod send;
mod show;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_session::body_pose::lane::Arrived;
use romevi_session::{PlayerId, Transform};

use crate::game::Game;
use crate::game::local::Reading;
use crate::platform::session::{FrameView, Session};

/// A pose is read and made ready this often at most.
pub(crate) const SEND_EVERY: Duration = Duration::from_millis(45);
/// Poses are sent only while another player is this near (metres): no one farther sees limbs.
pub(crate) const AUDIENCE: f32 = 300.0;
/// A stand-in shows no pose of its player for this long after a hit is shown on it.
pub(crate) const HIT_HOLD: Duration = Duration::from_millis(700);
/// ...and then comes back to the pose over this long.
pub(crate) const HIT_RETURN: Duration = Duration::from_millis(300);
/// How often what was sent and shown is summed up in the log.
const SUMMARY_EVERY: Duration = Duration::from_secs(30);

/// The newest pose of the local player's, for the session thread.
static OUTGOING: Mutex<Option<Vec<u8>>> = Mutex::new(None);
/// The poses that came, until the frame takes them.
static INCOMING: Mutex<Vec<Arrived>> = Mutex::new(Vec::new());
/// What the frame keeps between frames.
static STATE: Mutex<Option<State>> = Mutex::new(None);

/// What the frame keeps between frames.
#[derive(Default)]
struct State {
    sending: send::Sending,
    showing: show::Showing,
    /// The hooks were turned on.
    on: bool,
    summed: Option<Instant>,
    /// When each stand-in was last seen on a vehicle's way ([`with_ways`]).
    ways: BTreeMap<PlayerId, Instant>,
}

/// The newest pose of the local player's, taken by the session thread to send.
pub(crate) fn outgoing() -> Option<Vec<u8>> {
    OUTGOING.lock().ok()?.take()
}

/// Poses that came, from the session thread.
pub(crate) fn arrived(poses: Vec<Arrived>) {
    if poses.is_empty() {
        return;
    }
    if let Ok(mut incoming) = INCOMING.lock() {
        // The frame takes them every frame; a game held up keeps only the newest of each.
        incoming.extend(poses);
        let mut seen = std::collections::BTreeSet::new();
        incoming.reverse();
        incoming.retain(|arrived| seen.insert(arrived.sender));
        incoming.reverse();
    }
}

/// A seat taken back: what was kept is forgotten.
pub(crate) fn clear() {
    if let Ok(mut outgoing) = OUTGOING.lock() {
        *outgoing = None;
    }
    if let Ok(mut incoming) = INCOMING.lock() {
        incoming.clear();
    }
    if let Ok(mut state) = STATE.lock() {
        *state = None;
    }
    romevi_game::pose::target::set(HashMap::new());
}

/// Leaving the server for another (a switch): the pose hooks are turned off and the clips
/// stopped, then what was kept is forgotten.
pub(crate) fn leave(game: &Game) {
    if let Ok(mut state) = STATE.lock()
        && let Some(state) = state.as_mut()
        && state.on
    {
        romevi_game::pose::enable(false);
        show::stop_clips(game, &mut state.showing);
    }
    clear();
}

/// Whether the pose hooks are on for a server.
pub(crate) fn holds() -> bool {
    STATE
        .lock()
        .is_ok_and(|state| state.as_ref().is_some_and(|state| state.on))
}

/// How much of its player's pose a stand-in shows, `since` a hit was shown on it (none: no hit).
pub(crate) fn weight(since: Option<Duration>) -> f32 {
    match since {
        None => 1.0,
        Some(since) if since < HIT_HOLD => 0.0,
        Some(since) => ((since - HIT_HOLD).as_secs_f32() / HIT_RETURN.as_secs_f32()).min(1.0),
    }
}

/// The hits shown on stand-ins (when, by player) with the stand-ins on a vehicle's way among them
/// (`on_ways` now; `last`: when each was last on one, kept between frames): one on a way shows
/// none of its pose, as one just hit, and comes back to it over [`HIT_RETURN`] after the way.
pub(crate) fn with_ways(
    mut hits: BTreeMap<PlayerId, Instant>,
    last: &mut BTreeMap<PlayerId, Instant>,
    on_ways: &[PlayerId],
    now: Instant,
) -> BTreeMap<PlayerId, Instant> {
    for player in on_ways {
        last.insert(*player, now);
    }
    last.retain(|_, at| now.saturating_duration_since(*at) < HIT_RETURN);
    for (player, at) in last.iter() {
        // As a hit shown [`HIT_HOLD`] before: the hold is over, the way back starts.
        let held = at.checked_sub(HIT_HOLD).unwrap_or(*at);
        let hit = hits.entry(*player).or_insert(held);
        *hit = (*hit).max(held);
    }
    hits
}

/// Whether another player is within [`AUDIENCE`] of `me`.
pub(crate) fn watched(me: [f32; 3], others: &[(PlayerId, Transform)]) -> bool {
    others.iter().any(|(_, pose)| {
        let at = pose.position();
        (0..3).map(|k| (at[k] - me[k]).powi(2)).sum::<f32>() < AUDIENCE * AUDIENCE
    })
}

/// Once a frame, after the stand-ins: the combat roll's step (`crate::world::roll`), the local
/// player's pose read, and the stand-ins' given.
pub(crate) fn tick(game: &Game, session: &Session, view: &FrameView, reading: Option<&Reading>) {
    let (others, in_world) = (&view.others, view.in_world);
    // The combat roll's pose goes to the pose hooks with the stand-ins' poses.
    crate::world::roll::tick(game, in_world, reading);
    let poses = in_world && crate::platform::features::current().is_some();
    let hooked = romevi_game::pose::installed().is_some_and(|report| report.poses());
    let Ok(mut state) = STATE.lock() else { return };
    let state = state.get_or_insert_default();
    if !(poses && hooked) {
        if state.on {
            tracing::info!("body poses off (out of the server's world)");
            romevi_game::pose::enable(false);
            show::stop_clips(game, &mut state.showing);
            *state = State::default();
        }
        return;
    }
    if !state.on {
        tracing::info!(
            "body poses on: this game sends its player's and shows the others', with their clips"
        );
        romevi_game::pose::enable(true);
        state.on = true;
    }
    let now = Instant::now();
    if let Some(reading) = reading
        && let Some(pose) = send::send(game, &mut state.sending, reading, others, now)
        && let Ok(mut outgoing) = OUTGOING.lock()
    {
        *outgoing = Some(pose);
    }
    let came = INCOMING
        .lock()
        .map(|mut incoming| std::mem::take(&mut *incoming))
        .unwrap_or_default();
    let context = show::Context {
        delays: session.delays(),
        hits: with_ways(
            crate::combat::fight::stand_in_hits(),
            &mut state.ways,
            &crate::world::registry::on_ways(),
            now,
        ),
        now,
        local: crate::platform::session::clock(),
    };
    show::show(game, &mut state.showing, came, &context);
    summary(state, now);
}

/// Every [`SUMMARY_EVERY`]: what was sent and shown, for the log.
fn summary(state: &mut State, now: Instant) {
    if state
        .summed
        .is_some_and(|at| now.saturating_duration_since(at) < SUMMARY_EVERY)
    {
        return;
    }
    state.summed = Some(now);
    let (driven, composed, written) = romevi_game::pose::writes();
    tracing::info!(
        "body poses: {} sent, {} came, {} stand-ins shown; writes: {driven} in the step, {composed} in the compose, {written} in all",
        state.sending.sent,
        state.showing.came,
        state.showing.shown,
    );
}
