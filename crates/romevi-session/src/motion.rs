// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One sample of a player's character as their own game has it: where it is, how it moves, the
//! vehicle it sits in ([`Ride`]) and its fighting state ([`Combat`]).
//! These are the values; how they travel is [`crate::state`] (packed binary, with deltas).
use crate::Error; // B-a stub
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)] pub enum Gait { #[default] Still, Walk, Run, Sprint, } // B-a §2.1 Gait
impl Gait {
    pub(crate) const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Still),
            1 => Some(Self::Walk),
            2 => Some(Self::Run),
            3 => Some(Self::Sprint),
            _ => None,
        }
    }
}

pub mod action { // B-a stub
    pub const JUMPING: u16 = 1 << 0; // B-a §2.2 action
    pub const IN_AIR: u16 = 1 << 1; // B-a §2.2 action
    pub const SWIMMING: u16 = 1 << 2; // B-a §2.2 action
    pub const RAGDOLL: u16 = 1 << 3; // B-a §2.2 action
    pub const DEAD: u16 = 1 << 4; // B-a §2.2 action
    pub const AIMING: u16 = 1 << 5; // B-a §2.2 action
    pub const SHOOTING: u16 = 1 << 6; // B-a §2.2 action
    pub const IN_VEHICLE: u16 = 1 << 7; // B-a §2.2 action
    /// In melee: punching, kicking or swinging a melee weapon.
    pub const MELEE: u16 = 1 << 8;
    pub const RELOADING: u16 = 1 << 9;
    pub const CLIMBING: u16 = 1 << 10;
    /// Every flag this protocol knows; others are dropped when a sample is read.
    pub const KNOWN: u16 = (1 << 11) - 1;
} // B-a stub
#[derive(Clone, Copy, Debug, Default, PartialEq)] pub struct Action { pub velocity: [f32; 3], pub gait: Gait, pub flags: u16, } // B-a §2.3 Action
impl Action { pub const fn has(&self, flag: u16) -> bool { let _ = flag; panic!("B-a §2.3 has") } }
pub const DRIVER: i8 = -1; // B-a §2.4
pub const MAX_SEAT: i8 = 15; // B-a §2.4
#[derive(Clone, Copy, Debug, PartialEq)] pub struct Ride { pub model: u64, pub seat: i8, pub position: [f32; 3], pub rotation: [f32; 3], pub velocity: [f32; 3], } // B-a §2.5 Ride
impl Ride { pub const fn drives(&self) -> bool { panic!("B-a §2.5 drives") } }
#[derive(Clone, Copy, Debug, Default, PartialEq)] pub struct Combat { pub weapon: u32, pub health: u16, pub max_health: u16, pub aim: Option<[f32; 3]>, } // B-a §2.6 Combat
#[derive(Clone, Copy, Debug, PartialEq)] pub struct Transform { position: [f32; 3], heading: f32, action: Action, model: u64, ride: Option<Ride>, combat: Option<Combat>, } // B-a §2.7 Transform
impl Transform { // B-a stub
    pub fn new(position: [f32; 3], heading: f32) -> Result<Self, Error> { let _ = (position, heading); todo!("B-a §2.8 new") }
    pub fn with_action(self, action: Action) -> Result<Self, Error> { let _ = action; todo!("B-a §2.9 with_action") }
    /// The same pose with the character's model key.
    pub const fn with_model(self, model: u64) -> Self {
        Self { model, ..self }
    }

    pub fn with_ride(self, ride: Option<Ride>) -> Result<Self, Error> { let _ = ride; todo!("B-a §2.10 with_ride") }
    pub fn with_combat(self, combat: Option<Combat>) -> Result<Self, Error> { let _ = combat; todo!("B-a §2.11 with_combat") }
    pub const fn action(self) -> Action { panic!("B-a §2.12 action") }
    pub const fn model(self) -> u64 {
        self.model
    }

    pub const fn ride(self) -> Option<Ride> { panic!("B-a §2.12 ride") }
    pub const fn combat(self) -> Option<Combat> { panic!("B-a §2.12 combat") }
    pub const fn position(self) -> [f32; 3] { panic!("B-a §2.12 position") }
    pub const fn heading(self) -> f32 { panic!("B-a §2.12 heading") }
} // B-a stub
#[derive(Clone, Copy, Debug, PartialEq)] pub struct Motion { pub sequence: u32, pub transform: Option<Transform>, } // B-a §2.13 Motion
impl Motion { pub const fn is_newer_than(self, old: Self) -> bool { let _ = old; panic!("B-a §2.14 is_newer_than") } }
pub(crate) const fn newer(a: u32, b: u32) -> bool { let _ = (a, b); panic!("B-a §2.15 newer") }
#[cfg(test)] // B-a stub
mod tests { // B-a stub
    use super::*; // B-a stub

    #[test]
    fn sequences_wrap() {
        assert!(newer(1, 0));
        assert!(newer(0, u32::MAX));
        assert!(!newer(0, 0));
        assert!(!newer(0, 1));
    } // B-a stub
} // B-a stub
