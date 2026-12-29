// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The other players' poses on their stand-ins: each kept as it came, shown at the player's
//! delay, and handed to the game's pose code by skeleton; and their clips played on the
//! stand-ins and held to their players' time.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, Instant};

use romevi_game::pose::target::{Shown, Target};
use romevi_game::pose::{bones, clips, skeleton};
use romevi_game::spawn::{AnimFlags, ScriptedAnim, ai_flags, anim_flags};
use romevi_session::body_pose::lane::Arrived;
use romevi_session::body_pose::playback::Playback;
use romevi_session::body_pose::{BodyPose, Rig};
use romevi_session::clip::{Clip, RATE_UNIT};
use romevi_session::{PlayerId, remote::INTERPOLATION_DELAY};
use serde_json::json;

use crate::game::{Game, native};

/// A clip the game gave up on a stand-in (another task took it) is played again after this.
const PLAY_AGAIN: Duration = Duration::from_secs(1);
/// The least a body's pose is shown behind, in milliseconds: poses come about every 45, and one
/// shown nearer to the newest would stand still between two.
const LEAST_DELAY: f64 = 60.0;
/// How fast a stand-in's own animation comes back when its clip ends.
const STOP_BLEND: f32 = 4.0;
/// The bits of a cell above a 64-bit half.
const HIGH_HALF: u32 = 64;

/// What the frame knows besides the poses.
pub(super) struct Context {
    /// Each player's delay, in milliseconds.
    pub delays: Vec<(PlayerId, f64)>,
    /// When a hit was last shown on each stand-in.
    pub hits: BTreeMap<PlayerId, Instant>,
    pub now: Instant,
    /// This game's milliseconds.
    pub local: f64,
}

/// A stand-in's skeleton as last looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Body {
    skeleton: u64,
    shared: usize,
    print: u32,
}

/// A clip played on a stand-in.
#[derive(Clone, Copy, Debug)]
struct Playing {
    guid: u128,
    clip: Clip,
    at: Instant,
}

/// What showing keeps between frames.
#[derive(Default)]
pub(super) struct Showing {
    playback: Playback,
    /// Each player's newest pose as shown (with the bones held over), by the time it was read.
    newest: BTreeMap<PlayerId, (u32, Shown)>,
    bodies: BTreeMap<PlayerId, Body>,
    playing: BTreeMap<PlayerId, Playing>,
    /// Players whose rig differs from their stand-in's, told once.
    told: BTreeMap<PlayerId, (u32, u32)>,
    /// Players whose pose was first shown, told once.
    announced: BTreeSet<PlayerId>,
    pub(super) came: u64,
    pub(super) shown: usize,
}

/// A pose's turns and places as the game's pose code shows them.
pub(super) fn shown_of(pose: &BodyPose) -> Shown {
    Shown::new(
        usize::from(pose.rig.bones),
        pose.turns
            .iter()
            .map(|turn| (usize::from(turn.bone), turn.rotation)),
        pose.places
            .iter()
            .map(|place| (usize::from(place.bone), place.offset)),
    )
}

/// Whether a stand-in's body takes a pose of `rig`.
fn fits(body: &Body, rig: &Rig) -> bool {
    body.shared == usize::from(rig.bones) && body.print == rig.print
}

/// The frame's work: what came kept, and each stand-in given its player's pose.
pub(super) fn show(game: &Game, showing: &mut Showing, came: Vec<Arrived>, context: &Context) {
    for arrived in came {
        if let Ok(pose) = BodyPose::decode(&arrived.pose) {
            showing.came += 1;
            showing
                .playback
                .receive(arrived.sender, pose, context.local);
        }
    }
    showing.playback.prune(context.local);
    let players: Vec<PlayerId> = showing.playback.players().collect();
    showing.newest.retain(|player, _| players.contains(player));
    let mut targets = HashMap::new();
    for player in players {
        if let Some((skeleton, target)) = target_of(game, showing, player, context) {
            targets.insert(skeleton, target);
        }
    }
    showing.shown = targets.len();
    // The local player's own body, while a combat roll turns it over.
    targets.extend(crate::world::roll::target());
    romevi_game::pose::target::set(targets);
    clips::tidy(context.now);
}

/// `player`'s stand-in's skeleton and what it shows now; none when it shows its own animation.
fn target_of(
    game: &Game,
    showing: &mut Showing,
    player: PlayerId,
    context: &Context,
) -> Option<(u64, Target)> {
    let delay = context
        .delays
        .iter()
        .find(|(id, _)| *id == player)
        .map_or(INTERPOLATION_DELAY, |(_, delay)| delay.max(LEAST_DELAY));
    let Some(shown) = showing.playback.shown(player, context.local, delay) else {
        stop_clip(game, showing, player);
        return None;
    };
    let (from, to, fraction) = (shown.from.clone(), shown.to.clone(), shown.fraction);
    let guid = crate::world::registry::stand_in(player)?;
    let body = body_of(game, showing, player, guid)?;
    if !fits_told(showing, player, &body, &to.rig) || dying(game, guid) {
        stop_clip(game, showing, player);
        return None;
    }
    let newest = newest_shown(showing, player, &to);
    let weight = super::weight(
        context
            .hits
            .get(&player)
            .map(|at| context.now.saturating_duration_since(*at)),
    );
    if weight > 0.0 {
        drive_clip(
            game,
            showing,
            (player, guid),
            to.clips.first().copied(),
            context.now,
        );
    } else {
        stop_clip(game, showing, player);
    }
    if showing.announced.insert(player) {
        tracing::info!(
            "body poses: showing player {}'s pose (rig {:08X}, {} bones)",
            player.get(),
            body.print,
            body.shared
        );
    }
    Some((
        body.skeleton,
        Target {
            shared: body.shared,
            bones: bones::of(body.print, body.shared),
            shown: newest.from(&shown_of(&from), fraction),
            weight,
        },
    ))
}

/// Whether `body` takes a pose of `rig`; when not, told once for each pair of rigs.
fn fits_told(showing: &mut Showing, player: PlayerId, body: &Body, rig: &Rig) -> bool {
    if fits(body, rig) {
        return true;
    }
    if showing.told.get(&player) != Some(&(rig.print, body.print)) {
        tracing::info!(
            "body poses: player {}'s rig {:08X} ({} bones) is not their stand-in's {:08X} ({} bones): their own animation shows",
            player.get(),
            rig.print,
            rig.bones,
            body.print,
            body.shared
        );
        showing.told.insert(player, (rig.print, body.print));
    }
    false
}

/// Whether the stand-in `guid` is limp or dying: the game's own body shows then.
fn dying(game: &Game, guid: u128) -> bool {
    let ped = crate::game::entity(guid);
    game.bool(native!("IS_PED_DEAD_OR_DYING"), &[ped.clone(), json!(true)])
        || game.bool(native!("IS_PED_RAGDOLL"), std::slice::from_ref(&ped))
}

/// `player`'s newest pose as shown, the bones it left out held over from the one before.
fn newest_shown(showing: &mut Showing, player: PlayerId, to: &BodyPose) -> Shown {
    match showing.newest.get(&player) {
        Some((sampled, shown)) if *sampled == to.sampled => shown.clone(),
        before => {
            let fresh = shown_of(to);
            let shown = match before {
                Some((_, before)) => fresh.held_over(before),
                None => fresh,
            };
            showing.newest.insert(player, (to.sampled, shown.clone()));
            shown
        }
    }
}

/// The skeleton of `player`'s stand-in (`guid`), looked at anew when the stand-in changed.
fn body_of(game: &Game, showing: &mut Showing, player: PlayerId, guid: u128) -> Option<Body> {
    let image = game.image();
    // SAFETY: the frame tick, inside the framework's script scope (`Game::new`'s promise).
    let entity = unsafe { romevi_game::hooks::entity_address(image, guid) }?;
    // SAFETY: as above; the stand-in was found this frame.
    let skeleton = unsafe { romevi_game::pose::skeleton_of(image, entity) }?;
    if let Some(body) = showing
        .bodies
        .get(&player)
        .filter(|body| body.skeleton == skeleton)
    {
        return Some(*body);
    }
    let shape = skeleton::shape(image, skeleton)?;
    let parents = skeleton::parents(image, skeleton, &shape)?;
    let body = Body {
        skeleton,
        shared: shape.shared,
        print: skeleton::print(&parents),
    };
    showing.bodies.insert(player, body);
    Some(body)
}

/// Play `clip` on `player`'s stand-in (`guid`) and hold it to the player's time; none: stop.
fn drive_clip(
    game: &Game,
    showing: &mut Showing,
    (player, guid): (PlayerId, u128),
    clip: Option<Clip>,
    now: Instant,
) {
    let Some(clip) = clip else {
        stop_clip(game, showing, player);
        return;
    };
    let image = game.image();
    // SAFETY: as in `body_of`.
    let Some(entity) = (unsafe { romevi_game::hooks::entity_address(image, guid) }) else {
        return;
    };
    let Some(component) = clips::main_component(image, entity) else {
        return;
    };
    let same = showing.playing.get(&player).filter(|playing| {
        playing.guid == guid
            && playing.clip.dictionary == clip.dictionary
            && playing.clip.clip == clip.clip
    });
    let given_up = same.is_some_and(|playing| {
        now.saturating_duration_since(playing.at) > PLAY_AGAIN && !clips::running(component, now)
    });
    if (same.is_none() || given_up) && play(game, guid, &clip) {
        showing.playing.insert(
            player,
            Playing {
                guid,
                clip,
                at: now,
            },
        );
    }
    let held = clips::Held {
        dictionary: clip.dictionary,
        clip: clip.clip,
        phase: clip.phase_fraction(),
        rate: f32::from(clip.rate) / RATE_UNIT,
    };
    clips::drive(component, held, now);
}

/// Play `clip` on the stand-in `guid`, looping, beside what it does; false while its dictionary
/// loads.
fn play(game: &Game, guid: u128, clip: &Clip) -> bool {
    let dictionary = json!(clip.dictionary);
    game.run(
        native!("REQUEST_ANIM_DICT"),
        std::slice::from_ref(&dictionary),
    );
    if !game.bool(native!("HAS_ANIM_DICT_LOADED"), &[dictionary]) {
        return false;
    }
    let flags = AnimFlags::anim_ai(anim_flags::LOOPING, ai_flags::SECONDARY);
    let block = ScriptedAnim::new(clip.dictionary, clip.clip, flags);
    // SAFETY: the entity's two cells, then the address of the framework's own block, which lives
    // on this frame through the call and is as large as the native reads.
    unsafe {
        game.raw(
            native!("PLAY_ENTITY_SCRIPTED_ANIM"),
            &[
                guid as u64,
                (guid >> HIGH_HALF) as u64,
                (&raw const block) as u64,
            ],
        )
    };
    true
}

/// `player`'s stand-in's clip, if one plays, stopped: its own animation comes back.
fn stop_clip(game: &Game, showing: &mut Showing, player: PlayerId) {
    let Some(playing) = showing.playing.remove(&player) else {
        return;
    };
    let image = game.image();
    // SAFETY: as in `body_of`.
    if let Some(entity) = unsafe { romevi_game::hooks::entity_address(image, playing.guid) }
        && let Some(component) = clips::main_component(image, entity)
    {
        clips::release(component);
    }
    if game.valid(playing.guid) {
        game.run(
            native!("STOP_ANIM_TASK"),
            &[
                crate::game::entity(playing.guid),
                json!(playing.clip.dictionary),
                json!(playing.clip.clip),
                json!(STOP_BLEND),
            ],
        );
    }
}

/// Every clip played on a stand-in stopped.
pub(super) fn stop_clips(game: &Game, showing: &mut Showing) {
    let players: Vec<PlayerId> = showing.playing.keys().copied().collect();
    for player in players {
        stop_clip(game, showing, player);
    }
}
