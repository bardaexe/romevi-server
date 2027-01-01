// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' animations a resource played (`Order::Animation`): on the local player's ped and on
//! the other players' stand-ins, with `PLAY_ENTITY_SCRIPTED_ANIM` as the shared peds' tasks play
//! theirs (`crate::world::peds`).
//!
//! An order names the clip by its hashes and says how long it had played when the server sent
//! it. A clip with a duration that has passed by the time this game could play it is not
//! played; the game has no native for a clip's length, so a late game starts a clip at its start
//! phase rather than where it is now (`romevi_session::clip::phase_after` works that out once
//! the length is known). A dictionary that does not load within [`ANIMATION_LOAD_WAIT`] frames is
//! given up.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::spawn::{AnimFlags, ScriptedAnim};
use romevi_session::PlayerId;
use romevi_session::clip::blend_seconds;
use romevi_session::order::{Animation, Order};
use serde_json::json;

use crate::game::{Game, clips, entity as handle, native};

/// Frames a dictionary has to load before its animation is given up: about five seconds.
pub(crate) const ANIMATION_LOAD_WAIT: u32 = 300;
/// An entity's two cells: the high one is the guid shifted by this.
const HIGH_HALF: u32 = 64;

/// What happens next with a player's animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Its dictionary is loading, or its ped is not in this game yet.
    Wait,
    /// Play it now.
    Play,
    /// Its time is over, or its dictionary never loaded: forget it.
    Drop,
}

/// An animation the server ordered, as this game keeps it.
#[derive(Clone, Debug, PartialEq)]
struct Wanted {
    animation: Animation,
    received: Instant,
    /// Frames spent waiting for the dictionary.
    waited: u32,
}

/// Each player's animation still to play, and the stops still to carry out.
#[derive(Default)]
struct Animations {
    wanted: BTreeMap<PlayerId, Wanted>,
    /// What each player was last given to play, for whoever takes their stand-in's place ([`going_on`]).
    played: BTreeMap<PlayerId, Wanted>,
    /// Players whose animation stops.
    stops: Vec<PlayerId>,
}

static ANIMATIONS: Mutex<Option<Animations>> = Mutex::new(None);

/// What to do with an animation that had played `elapsed` when it arrived, `since` ago, for
/// `duration` (ms, negative: its own length), its dictionary loaded or not after `waited` frames.
pub(crate) fn step(
    duration: i32,
    elapsed: u32,
    since: Duration,
    loaded: bool,
    waited: u32,
) -> Step {
    let played = u128::from(elapsed) + since.as_millis();
    if u128::try_from(duration).is_ok_and(|duration| played >= duration) {
        return Step::Drop;
    }
    match (loaded, waited >= ANIMATION_LOAD_WAIT) {
        (true, _) => Step::Play,
        (false, true) => Step::Drop,
        (false, false) => Step::Wait,
    }
}

/// From the session thread: the server's animation orders of one turn.
pub(crate) fn orders(received: &[Order]) {
    let Ok(mut guard) = ANIMATIONS.lock() else {
        return;
    };
    let animations = guard.get_or_insert_with(Animations::default);
    for order in received {
        let Order::Animation(animation) = order else {
            continue;
        };
        if animation.player == 0 {
            continue;
        }
        let player = PlayerId::new(animation.player);
        animations.wanted.remove(&player);
        animations.played.remove(&player);
        match animation.clip.filter(|clip| clip.valid()) {
            Some(_) => {
                animations.wanted.insert(
                    player,
                    Wanted {
                        animation: animation.clone(),
                        received: Instant::now(),
                        waited: 0,
                    },
                );
            }
            None => animations.stops.push(player),
        }
    }
}

/// The session ended: its animations are void.
pub(crate) fn clear() {
    if let Ok(mut guard) = ANIMATIONS.lock() {
        *guard = None;
    }
}

/// Whether an animation of a server waits to play or stop (a switch clears them; the player's
/// own tasks are ended with the player's ped).
pub(crate) fn holds() -> bool {
    ANIMATIONS.lock().is_ok_and(|guard| {
        guard
            .as_ref()
            .is_some_and(|animations| !animations.wanted.is_empty() || !animations.stops.is_empty())
    })
}

/// Once a frame: the stops carried out, and the animations whose peds and dictionaries are
/// ready played.
pub(crate) fn tick(game: &Game) {
    let Ok(mut guard) = ANIMATIONS.lock() else {
        return;
    };
    let Some(animations) = guard.as_mut() else {
        return;
    };
    for player in std::mem::take(&mut animations.stops) {
        if let Some(ped) = ped_of(game, player) {
            game.run(
                native!("CLEAR_PED_TASKS"),
                &[handle(ped), json!(false), json!(false)],
            );
        }
    }
    let Animations { wanted, played, .. } = animations;
    wanted.retain(|player, wanted| {
        let next = advance(game, *player, wanted);
        if next == Step::Play {
            played.insert(*player, wanted.clone());
        }
        next == Step::Wait
    });
}

/// An animation a stand-in plays, and how far it is: for whoever takes its place.
pub(crate) struct GoingOn(Box<ScriptedAnim>);

/// What the stand-in `ped` of `player` plays now, if it plays anything.
pub(crate) fn going_on(game: &Game, player: PlayerId, ped: u128) -> Option<GoingOn> {
    let mut guard = ANIMATIONS.lock().ok()?;
    let played = &mut guard.as_mut()?.played;
    let Wanted {
        animation,
        received,
        ..
    } = played.get(&player)?;
    let phase = animation
        .clip
        .and_then(|clip| clips::phase(game, &handle(ped), clip.dictionary, clip.clip));
    let Some(phase) = phase else {
        // Over: it is not looked at again.
        played.remove(&player);
        return None;
    };
    let block = block(animation, received.elapsed())?.going_on(phase);
    Some(GoingOn(Box::new(block)))
}

impl GoingOn {
    /// `ped` goes on with it.
    pub(crate) fn play_on(&self, game: &Game, ped: u128) {
        give(game, ped, &self.0);
    }
}

/// One animation's frame: played, dropped, or still to wait for.
fn advance(game: &Game, player: PlayerId, wanted: &mut Wanted) -> Step {
    let Some(clip) = wanted.animation.clip else {
        return Step::Drop;
    };
    let Some(ped) = ped_of(game, player) else {
        return Step::Wait;
    };
    let dictionary = json!(clip.dictionary);
    let exists = game.bool(
        native!("DOES_ANIM_DICT_EXIST"),
        std::slice::from_ref(&dictionary),
    );
    if exists {
        game.run(
            native!("REQUEST_ANIM_DICT"),
            std::slice::from_ref(&dictionary),
        );
    }
    let loaded = exists && game.bool(native!("HAS_ANIM_DICT_LOADED"), &[dictionary]);
    let Wanted {
        animation,
        received,
        waited,
    } = wanted;
    let next = step(
        animation.duration,
        animation.elapsed,
        received.elapsed(),
        loaded,
        *waited,
    );
    match next {
        Step::Wait => *waited = waited.saturating_add(1),
        Step::Drop => {}
        Step::Play => play(game, ped, animation, received.elapsed()),
    }
    next
}

/// The ped this game shows for `player`.
fn ped_of(game: &Game, player: PlayerId) -> Option<u128> {
    // SAFETY: called from the frame's tick, in the framework's script scope.
    unsafe { crate::world::registry::player_ped(game.image(), player.get()) }
        .filter(|ped| game.valid(*ped))
}

/// The milliseconds an animation of `duration` (ms, negative: its own length) has left, when it
/// had played `elapsed` when it arrived, `since` ago; none for its own length.
pub(crate) fn time_left(duration: i32, elapsed: u32, since: Duration) -> Option<u32> {
    let duration = u128::try_from(duration).ok()?;
    let played = u128::from(elapsed) + since.as_millis();
    Some(u32::try_from(duration.saturating_sub(played)).unwrap_or(u32::MAX))
}

/// The block `animation` plays with, `since` after it arrived: its clip, phase, rate, flags,
/// blends, bone filter and the time it has left.
pub(crate) fn block(animation: &Animation, since: Duration) -> Option<ScriptedAnim> {
    let clip = animation.clip?;
    let flags = AnimFlags::scripted(
        u64::from(clip.flags),
        u64::from(animation.ai_flags),
        u64::from(animation.ik_flags),
    );
    let left = time_left(animation.duration, animation.elapsed, since);
    Some(
        ScriptedAnim::new(clip.dictionary, clip.clip, flags)
            .at(clip.phase_fraction(), clip.rate_multiple())
            .blending(
                blend_seconds(animation.blend_in_ms),
                blend_seconds(animation.blend_out_ms),
            )
            .filtered(animation.filter)
            .lasting(left),
    )
}

/// Play `animation` on `ped`, `since` after it arrived.
fn play(game: &Game, ped: u128, animation: &Animation, since: Duration) {
    if let Some(block) = block(animation, since) {
        give(game, ped, &block);
    }
}

fn give(game: &Game, ped: u128, block: &ScriptedAnim) {
    // SAFETY: the entity's two cells, then the address of the framework's own block, which
    // lives on this frame through the call and is as large as the native reads (the task copies
    // what it keeps).
    unsafe {
        game.raw(
            native!("PLAY_ENTITY_SCRIPTED_ANIM"),
            &[
                ped as u64,
                (ped >> HIGH_HALF) as u64,
                std::ptr::from_ref(block) as u64,
            ],
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_game::spawn::anim_field;
    use romevi_session::clip::{Clip, phase_units, rate_units};

    #[test]
    fn an_animation_waits_for_its_dictionary_and_not_past_its_time() {
        let now = Duration::ZERO;
        assert_eq!(step(-1, 0, now, true, 0), Step::Play);
        assert_eq!(step(-1, 0, now, false, 0), Step::Wait);
        assert_eq!(step(-1, 0, now, false, ANIMATION_LOAD_WAIT), Step::Drop);
        // 3 s long, 2.5 s played when sent, 0.4 s since: still on; 0.6 s since: over.
        let since = Duration::from_millis(400);
        assert_eq!(step(3000, 2500, since, true, 0), Step::Play);
        assert_eq!(
            step(3000, 2500, Duration::from_millis(600), true, 0),
            Step::Drop
        );
        // Its own length (or a loop) is never over by time.
        assert_eq!(step(-1, u32::MAX, since, true, 0), Step::Play);
    }

    #[test]
    fn the_block_carries_the_clip_its_phase_rate_and_flags() {
        let clip = Clip {
            phase: phase_units(0.5),
            rate: rate_units(2.0),
            ..Clip::script(0xAABB_CCDD, 0x1122_3344, 1)
        };
        let animation = Animation {
            player: 2,
            clip: Some(clip),
            ai_flags: 1,
            ik_flags: 0x8000,
            blend_in_ms: 250,
            blend_out_ms: 500,
            filter: 0x0F11_7E25,
            duration: -1,
            elapsed: 0,
        };
        let made = block(&animation, Duration::ZERO).unwrap();
        let read = |at: usize| u32::from_le_bytes(made.0[at..at + 4].try_into().unwrap());
        let float = |at: usize| f32::from_bits(read(at));
        assert_eq!(read(anim_field::DICTIONARY), 0xAABB_CCDD);
        assert_eq!(read(anim_field::CLIP), 0x1122_3344);
        assert!((float(anim_field::PHASE) - 0.5).abs() < 1e-4);
        assert_eq!(float(anim_field::SPEED), 2.0);
        assert_eq!(read(anim_field::DURATION), ScriptedAnim::NO_DURATION);
        assert_eq!(read(anim_field::ANIM_FLAGS), 1);
        assert_eq!(read(anim_field::IK_FLAGS), 0x8000);
        assert_eq!(float(anim_field::BLEND_IN), 0.25);
        assert_eq!(float(anim_field::BLEND_OUT), 0.5);
        assert_eq!(read(anim_field::FILTER), 0x0F11_7E25);
        assert!(made.secondary());
        // Without a filter the block keeps the 1.0 it always had there.
        let unfiltered = block(
            &Animation {
                filter: 0,
                ..animation
            },
            Duration::ZERO,
        )
        .unwrap();
        assert_eq!(
            unfiltered.0[anim_field::FILTER..anim_field::FILTER + 4],
            ScriptedAnim::ONE.to_le_bytes()
        );
        // 3 s long, 1 s played when sent, 0.5 s since: 1.5 s left.
        let timed = Animation {
            duration: 3000,
            elapsed: 1000,
            ..animation
        };
        let made = block(&timed, Duration::from_millis(500)).unwrap();
        assert_eq!(
            u32::from_le_bytes(
                made.0[anim_field::DURATION..anim_field::DURATION + 4]
                    .try_into()
                    .unwrap()
            ),
            1500
        );
        assert!(
            block(
                &Animation {
                    clip: None,
                    ..animation
                },
                Duration::ZERO
            )
            .is_none()
        );
    }

    #[test]
    fn an_animation_s_time_left_is_its_length_less_what_has_played() {
        assert_eq!(time_left(-1, 0, Duration::ZERO), None);
        assert_eq!(time_left(3000, 0, Duration::ZERO), Some(3000));
        assert_eq!(time_left(3000, 2500, Duration::from_millis(400)), Some(100));
        assert_eq!(time_left(3000, 2500, Duration::from_millis(600)), Some(0));
    }
}
