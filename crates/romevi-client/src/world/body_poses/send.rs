// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The local player's pose: their skeleton read through the game's pose code, the bones worth
//! sending chosen, and the pose written in the protocol's format.

use std::collections::HashMap;
use std::time::Instant;

use romevi_game::pose::{bones, clips, sample};
use romevi_session::body_pose::{self, BodyPose, MAX_CLIPS, MAX_PLACES, Place, Rig, Turn};
use romevi_session::clip::{Clip, ClipSource, phase_units, rate_units};
use romevi_session::{PlayerId, Transform};

use crate::game::Game;
use crate::game::local::Reading;

/// What sending keeps between frames.
#[derive(Default)]
pub(super) struct Sending {
    last: Option<Instant>,
    /// Each rig's recent motion, by its print.
    motions: HashMap<u32, sample::Motion>,
    /// Poses made ready, in all.
    pub(super) sent: u64,
}

/// The local player's pose when one is due: another player near, and [`super::SEND_EVERY`]
/// since the last.
pub(super) fn send(
    game: &Game,
    sending: &mut Sending,
    reading: &Reading,
    (others, with_clips): (&[(PlayerId, Transform)], bool),
    now: Instant,
) -> Option<Vec<u8>> {
    if !super::watched(reading.position, others)
        || sending
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < super::SEND_EVERY)
    {
        return None;
    }
    sending.last = Some(now);
    let image = game.image();
    let guid = u128::from_str_radix(reading.ped.as_str()?, 16).ok()?;
    // SAFETY: the frame tick, inside the framework's script scope (`Game::new`'s promise); the
    // ped is the local player's, found this frame.
    let entity = unsafe { romevi_game::hooks::entity_address(image, guid) }?;
    // SAFETY: as above.
    let skeleton = unsafe { romevi_game::pose::skeleton_of(image, entity) }?;
    let sample = sample::read(image, skeleton)?;
    let shared = sample.shape.shared;
    let rig = Rig {
        model: reading.model as u32,
        bones: u16::try_from(shared)
            .ok()
            .filter(|&bones| bones <= body_pose::MAX_BONES)?,
        print: sample.print,
    };
    let rig_bones = bones::of(sample.print, shared);
    bones::watch(HashMap::from([(
        skeleton,
        std::sync::Arc::clone(&rig_bones),
    )]));
    let motion = sending.motions.entry(sample.print).or_default();
    motion.observe(&sample);
    let clips = if with_clips {
        clips::capture(image, entity)
            .iter()
            .filter_map(clip_of)
            .take(MAX_CLIPS)
            .collect()
    } else {
        Vec::new()
    };
    let most_turns = body_pose::turns_that_fit(rig.bones, MAX_PLACES, clips.len());
    let chosen = motion.choose(&rig_bones, most_turns);
    let bytes = pose(rig, &chosen, clips).encode().ok()?;
    if sending.sent == 0 {
        tracing::info!(
            "body poses: first pose sent: rig {:08X} of model {:08X}, {} bones, {} turns, {} places, {} bytes",
            rig.print,
            rig.model,
            rig.bones,
            chosen.turns.len(),
            chosen.places.len(),
            bytes.len()
        );
    }
    sending.sent += 1;
    Some(bytes)
}

/// The protocol's pose of `rig` from the bones chosen and the clips played.
pub(super) fn pose(rig: Rig, chosen: &sample::Chosen, clips: Vec<Clip>) -> BodyPose {
    BodyPose {
        rig,
        sampled: crate::platform::session::clock() as u32,
        turns: chosen
            .turns
            .iter()
            .map(|&(bone, rotation)| Turn {
                bone: bone as u16,
                rotation,
            })
            .collect(),
        places: chosen
            .places
            .iter()
            .filter(|(_, offset)| {
                offset
                    .iter()
                    .all(|axis| axis.abs() <= body_pose::PLACE_LIMIT)
            })
            .map(|&(bone, offset)| Place {
                bone: bone as u16,
                offset,
            })
            .collect(),
        clips,
    }
}

/// A clip the body plays, as the protocol carries it: how far through it is, at its own speed.
pub(super) fn clip_of(playing: &clips::Playing) -> Option<Clip> {
    let clip = Clip {
        dictionary: playing.dictionary,
        clip: playing.clip,
        phase: phase_units(playing.time / playing.length),
        rate: rate_units(1.0),
        flags: 0,
        source: ClipSource::Observed,
    };
    clip.valid().then_some(clip)
}
