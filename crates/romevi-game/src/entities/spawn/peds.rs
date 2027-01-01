// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Peds: the cells that create one, the request that gives one an item, and the block the
//! game's animation native takes.

use super::*;

/// A cell of `VI_CREATE_PED_ASYNC` the game's own calls always fill with this value; what it
/// means is not known.
const PED_CREATE_CONSTANT: i32 = -15_793_149;
/// In [`give_request`], as dwords: the item key (`+0x10`), the mode (`+0x18`), the amount
/// (`+0x1C`) and the reason (`+0x24`).
const REQUEST_ITEM: usize = 4;
const REQUEST_MODE: usize = 6;
const REQUEST_AMOUNT: usize = 7;
const REQUEST_REASON: usize = 9;

/// The cells `VI_CREATE_PED_ASYNC` takes, as the game's own calls give them: model, position,
/// heading (radians), true, false, true, (unread), a per-call number (0 works), -15793149,
/// true, two cells (0, 0 work), the task type's token.
pub fn ped_cells(model: u64, position: [f32; 3], heading: f32, token: u32) -> [u64; 14] {
    let float = |value: f32| u64::from(value.to_bits());
    [
        model,
        float(position[0]) | float(position[1]) << 32,
        float(position[2]),
        float(heading),
        1,
        0,
        1,
        0,
        0,
        u64::from(PED_CREATE_CONSTANT as u32),
        1,
        0,
        0,
        u64::from(token),
    ]
}

/// The 48-byte request `VI_GIVE_ITEM_TO_PED_ASYNC` takes in its cells 2 to 7, as dwords, for
/// giving `item` (the 32-bit hash of an upper-case `WEAPONSPEC_` name for a weapon):
/// `+0x00`-`+0x0F` not read; `+0x10` the item key; `+0x14` a preset key used instead (0);
/// `+0x18` the mode (2, the usual quantity); `+0x1C` the amount (-1); `+0x20` an option (0);
/// `+0x24` the reason ([`GIVE_REASON`]); `+0x28` 0, 1 or 2 (0); `+0x2C` an option (0). This is
/// how the game's own weapon cheats fill it, and vicehook's `giveWeapon`, which gave weapons in
/// the game.
pub fn give_request(item: u32) -> [u32; 12] {
    let mut request = [0u32; 12];
    request[REQUEST_ITEM] = item;
    request[REQUEST_MODE] = GIVE_USUAL_QUANTITY;
    request[REQUEST_AMOUNT] = u32::MAX;
    request[REQUEST_REASON] = GIVE_REASON;
    request
}

/// The cells `VI_GIVE_ITEM_TO_PED_ASYNC` takes: the ped (two cells), [`give_request`] (six),
/// the cancel token (0) and the give task type's token.
pub fn give_cells(ped: u128, item: u32, token: u32) -> [u64; 10] {
    let request = give_request(item);
    let mut cells = [0u64; 10];
    cells[0] = ped as u64;
    cells[1] = (ped >> 64) as u64;
    for (cell, pair) in cells[2..8].iter_mut().zip(request.as_chunks::<2>().0) {
        *cell = u64::from(pair[0]) | u64::from(pair[1]) << 32;
    }
    cells[9] = u64::from(token);
    cells
}

/// `PLAY_ENTITY_SCRIPTED_ANIM`'s script task id, as `GET_SCRIPT_TASK_STATUS` takes it; a
/// secondary animation ([`ai_flags::SECONDARY`]) is [`SECONDARY_ANIM_TASK`].
pub const SCRIPTED_ANIM_TASK: i32 = 0x97;
pub const SECONDARY_ANIM_TASK: i32 = 0x98;

/// Bits of an animation's flags (the game's `eAnimFlags`, bit numbers from its reflection
/// data). Bit 0 is copied to the task's looping flag. Seen in the game: `LOOPING` starts the
/// clip again at its end and `HOLD_LAST_FRAME` holds its last frame.
pub mod anim_flags {
    pub const LOOPING: u64 = 1 << 0;
    pub const HOLD_LAST_FRAME: u64 = 1 << 1;
    pub const NOT_INTERRUPTABLE: u64 = 1 << 2;
    pub const ADDITIVE: u64 = 1 << 3;
    pub const EXTRACT_INITIAL_OFFSET: u64 = 1 << 4;
    pub const TAG_SYNC_IN: u64 = 1 << 5;
    pub const TAG_SYNC_OUT: u64 = 1 << 6;
    pub const TAG_SYNC_CONTINUOUS: u64 = 1 << 7;
    pub const USE_MOVER_EXTRACTION: u64 = 1 << 8;
}

/// Bits of an animation task's AI flags (`eTaskAnimationAiFlags`). With bit 0 the native gives
/// the task as the ped's secondary one.
pub mod ai_flags {
    pub const SECONDARY: u64 = 1 << 0;
    pub const ABORT_ON_PED_MOVEMENT: u64 = 1 << 1;
    pub const EXIT_AFTER_INTERRUPTED: u64 = 1 << 2;
    pub const FORCE_START: u64 = 1 << 3;
    pub const DONT_EXIT_ON_DEATH: u64 = 1 << 5;
}

/// Bits of an animation task's physics flags (`eTaskAnimationPhysicsControlFlags`).
pub mod physics_flags {
    pub const OVERRIDE_PHYSICS: u32 = 1 << 0;
    pub const ACTIVATE_RAGDOLL_ON_COLLISION: u32 = 1 << 4;
}

/// Bits of an animation's IK flags (`eIkControlFlags`, bit numbers from the game's reflection
/// data). The task's constructor (`+0x4A4E870`) copies bits 0, 15 and 16 of the block's
/// [`anim_field::IK_FLAGS`] into its IK settings. The game's own script that plays a standing
/// fidget on a ped as a secondary task passes [`UPPERBODY`](ik_flags::UPPERBODY); whether that
/// alone keeps a clip to the upper body is not yet seen in the game.
pub mod ik_flags {
    pub const DISABLE_LEG_IK: u64 = 1 << 0;
    pub const UPPERBODY: u64 = 1 << 15;
    pub const UPPERBODY_TAGS: u64 = 1 << 16;
}

/// The four flag sets an animation takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnimFlags {
    pub anim: u64,
    pub ai: u64,
    pub ik: u64,
    pub physics: u32,
}

impl AnimFlags {
    /// An animation with the game's own `eAnimFlags` ([`anim_flags`]) and no other set.
    pub const fn anim(flags: u64) -> Self {
        Self {
            anim: flags,
            ai: 0,
            ik: 0,
            physics: 0,
        }
    }

    /// An animation with the game's own `eAnimFlags` ([`anim_flags`]) and
    /// `eTaskAnimationAiFlags` ([`ai_flags`]), the two sets `TaskPlayAnim` takes; no other set.
    pub const fn anim_ai(flags: u64, ai: u64) -> Self {
        Self {
            anim: flags,
            ai,
            ik: 0,
            physics: 0,
        }
    }

    /// An animation with the three sets a script gives: `eAnimFlags` ([`anim_flags`]),
    /// `eTaskAnimationAiFlags` ([`ai_flags`]) and `eIkControlFlags` ([`ik_flags`]), each as it is.
    pub const fn scripted(flags: u64, ai: u64, ik: u64) -> Self {
        Self {
            anim: flags,
            ai,
            ik,
            physics: 0,
        }
    }
}

/// Where each field of [`ScriptedAnim`] is, from its start. The native reads the fields from
/// `+0x08`; `+0x00` is not read (a script's struct header).
pub mod anim_field {
    /// The clip dictionary's 32-bit hash; nothing of the clip is taken when it is 0. The task
    /// looks it up among the loaded dictionaries.
    pub const DICTIONARY: usize = 0x08;
    /// The clip's 32-bit hash, beside the dictionary as in the game's clip references.
    pub const CLIP: usize = 0x0C;
    /// Where in the clip it starts, 0 to 1 (engine default 0; traced, not yet seen in the game).
    pub const PHASE: usize = 0x10;
    /// The playback speed (f32): 1.0 plays the clip at its own speed; at 0 the body holds the
    /// clip's first frame. Seen in the game.
    pub const SPEED: usize = 0x14;
    /// Two floats that are 1.0 in a block seen playing in the game; what they do is unknown.
    pub const UNKNOWN_ONE: usize = 0x18;
    pub const UNKNOWN_TWO: usize = 0x1C;
    /// [`UNKNOWN_TWO`] read as a dword: the 32-bit hash of the name of a bone filter, which
    /// keeps the clip to some of the body's bones (0: all of them). The native copies it to the
    /// request only when it is not 0. An unverified reading, not yet seen in the game: it needs
    /// a check in the game (a clip played while the ped walks, with this at 1.0, at 0 and at an
    /// upper-body filter's hash), and [`super::ScriptedAnim::filtered`] writes it only when a
    /// resource gives a filter.
    pub const FILTER: usize = UNKNOWN_TWO;
    /// Blend in and out (f32): how long the clip takes to come in and to go, in seconds. The
    /// clip request's own default is 8.0 for each. Read in the game's code: the task hands the
    /// blend in, unchanged, to the same clip-network parameter that the engine's own callers
    /// give 0.0 (no blend) or, when their data has none, 0.25; the game's reflected records with
    /// the same four flag sets name these fields blend in and out *times*, and the game's scripts
    /// pass 0.125 to 1.0 here. So they are durations, not speeds; the unit (seconds) is not yet
    /// seen in the game.
    pub const BLEND_IN: usize = 0x20;
    pub const BLEND_OUT: usize = 0x24;
    /// How long the clip plays, in milliseconds (u32); [`super::ScriptedAnim::NO_DURATION`] for
    /// no set length. Seen in the game.
    pub const DURATION: usize = 0x28;
    /// Eight bytes, 0 by default.
    pub const EXTRA: usize = 0x2C;
    /// `eTaskAnimationPhysicsControlFlags` (32 bits); bit 0 makes the native act on the ped's
    /// physics first.
    pub const PHYSICS_FLAGS: usize = 0x34;
    /// `eAnimFlags` (64 bits, [`super::anim_flags`]). Seen in the game: 1 starts the clip again
    /// at its end, 2 holds its last frame, `0x400` keeps it from playing.
    pub const ANIM_FLAGS: usize = 0x38;
    /// `eTaskAnimationAiFlags` (64 bits); bit 0 makes it the secondary task.
    pub const AI_FLAGS: usize = 0x40;
    /// `eIkControlFlags` (64 bits); bits 0, 15 and 16 go to the task's IK settings.
    pub const IK_FLAGS: usize = 0x48;
    /// A third blend (f32; the request's own default 8.0). What it times is not known (the anim
    /// scenes' records have a mover blend-in beside blend in and out); the game's scripts pass
    /// -1.0 ([`super::ScriptedAnim::THIRD_BLEND_UNSET`]) here.
    pub const BLEND_THIRD: usize = 0x50;
    /// A dword taken only when not 0.
    pub const OPTION_2: usize = 0x54;
    /// A place and a rotation (16 bytes each; the clip's copy reads the rotation as degrees);
    /// a place of 0 is none.
    pub const POSITION: usize = 0x58;
    pub const ROTATION: usize = 0x68;
    /// A second clip of the same dictionary (0: none) and eight bytes taken with it.
    pub const SECOND_CLIP: usize = 0x78;
    pub const SECOND_CLIP_EXTRA: usize = 0x7C;
    /// A byte; the task keeps its opposite.
    pub const LAST: usize = 0x88;
}

/// The block `PLAY_ENTITY_SCRIPTED_ANIM(entity, &block)` takes, laid out from the native's
/// reads (`+0x44C15B0` → `+0x44F2930` → the task's constructor `+0x4A4E870`). Fields the
/// framework does not set hold the values the engine would keep when not given; see
/// `docs/design/NATIVES-TRACED.md` for what each field does and how sure that is.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptedAnim(pub [u8; Self::SIZE]);

impl ScriptedAnim {
    pub const SIZE: usize = 0x90;
    /// The clip request's own default for each blend ([`anim_field::BLEND_IN`]), kept by a block
    /// that is not given [`ScriptedAnim::blending`].
    pub const BLEND: f32 = 8.0;
    /// What the game's scripts put in [`anim_field::BLEND_THIRD`] (10 of their 33 calls of the
    /// native): -1.0, a value no time takes.
    pub const THIRD_BLEND_UNSET: f32 = -1.0;
    /// The clip's own speed, and what [`anim_field::UNKNOWN_ONE`] and
    /// [`anim_field::UNKNOWN_TWO`] hold.
    pub const ONE: f32 = 1.0;
    /// [`anim_field::DURATION`]'s value for a clip with no set length.
    pub const NO_DURATION: u32 = u32::MAX;

    /// Play `clip` of `dictionary` (their 32-bit hashes) with `flags`, from where the entity is,
    /// at its own speed and with no set length.
    pub fn new(dictionary: u32, clip: u32, flags: AnimFlags) -> Self {
        let mut block = Self([0; Self::SIZE]);
        block.put(anim_field::DICTIONARY, &dictionary.to_le_bytes());
        block.put(anim_field::CLIP, &clip.to_le_bytes());
        block.put(anim_field::PHASE, &0f32.to_le_bytes());
        block.put(anim_field::SPEED, &Self::ONE.to_le_bytes());
        block.put(anim_field::UNKNOWN_ONE, &Self::ONE.to_le_bytes());
        block.put(anim_field::UNKNOWN_TWO, &Self::ONE.to_le_bytes());
        block.put(anim_field::DURATION, &Self::NO_DURATION.to_le_bytes());
        block.put(anim_field::BLEND_IN, &Self::BLEND.to_le_bytes());
        block.put(anim_field::BLEND_OUT, &Self::BLEND.to_le_bytes());
        block.put(anim_field::BLEND_THIRD, &Self::BLEND.to_le_bytes());
        block.put(anim_field::PHYSICS_FLAGS, &flags.physics.to_le_bytes());
        block.put(anim_field::ANIM_FLAGS, &flags.anim.to_le_bytes());
        block.put(anim_field::AI_FLAGS, &flags.ai.to_le_bytes());
        block.put(anim_field::IK_FLAGS, &flags.ik.to_le_bytes());
        block
    }

    /// Start `phase` (0 to 1) through the clip and play it at `rate` times its own speed. The
    /// speed's place is seen in the game; the phase's is traced, not yet seen.
    pub fn at(mut self, phase: f32, rate: f32) -> Self {
        self.put(anim_field::PHASE, &phase.clamp(0.0, 1.0).to_le_bytes());
        self.put(anim_field::SPEED, &rate.to_le_bytes());
        self
    }

    /// Go on `phase` (0 to 1) through the clip at once, for somebody else who was that far.
    pub fn going_on(mut self, phase: f32) -> Self {
        self.put(anim_field::PHASE, &phase.clamp(0.0, 1.0).to_le_bytes());
        self.put(anim_field::BLEND_IN, &0f32.to_le_bytes());
        self
    }

    /// Blend the clip in over `blend_in` and out over `blend_out` (seconds,
    /// [`anim_field::BLEND_IN`]), as the game's scripts do: their third blend is
    /// [`ScriptedAnim::THIRD_BLEND_UNSET`].
    pub fn blending(mut self, blend_in: f32, blend_out: f32) -> Self {
        self.put(anim_field::BLEND_IN, &blend_in.max(0.0).to_le_bytes());
        self.put(anim_field::BLEND_OUT, &blend_out.max(0.0).to_le_bytes());
        self.put(
            anim_field::BLEND_THIRD,
            &Self::THIRD_BLEND_UNSET.to_le_bytes(),
        );
        self
    }

    /// Keep the clip to the bones of the filter named by `filter` (its 32-bit hash,
    /// [`anim_field::FILTER`]; an unverified reading). 0 leaves the block as it was.
    pub fn filtered(mut self, filter: u32) -> Self {
        if filter != 0 {
            self.put(anim_field::FILTER, &filter.to_le_bytes());
        }
        self
    }

    /// Play it for `milliseconds` (none: no set length).
    pub fn lasting(mut self, milliseconds: Option<u32>) -> Self {
        let duration = milliseconds.unwrap_or(Self::NO_DURATION);
        self.put(anim_field::DURATION, &duration.to_le_bytes());
        self
    }

    pub(super) fn put(&mut self, at: usize, bytes: &[u8]) {
        self.0[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// Whether it plays as the secondary task (`GET_SCRIPT_TASK_STATUS` id 0x98, not 0x97).
    pub fn secondary(&self) -> bool {
        self.0[anim_field::AI_FLAGS] & 1 != 0
    }

    /// The script task id its end shows under.
    pub fn task_id(&self) -> i32 {
        if self.secondary() {
            SECONDARY_ANIM_TASK
        } else {
            SCRIPTED_ANIM_TASK
        }
    }
}
