// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! What an [`Observation`]'s body holds, by its kind: facts a server saw or did, with no
//! judgement in them. A kind this crate does not know is no error: it is skipped.

use crate::Observation;
use crate::codec::{Field, Malformed, Reader, Writer};
use crate::signal::wire_enum;

/// What a server did, or let a resource do, to a player: the bits of [`Fact::Expected`] and
/// [`Fact::Holding`]. Each says what may look unusual in the player's game because of it.
pub mod effect {
    pub const MOVES: u32 = 1 << 0;
    pub const VELOCITY: u32 = 1 << 1;
    pub const HEALTH: u32 = 1 << 2;
    pub const ARMOUR: u32 = 1 << 3;
    pub const INVINCIBLE: u32 = 1 << 4;
    pub const VISIBLE: u32 = 1 << 5;
    pub const WEAPON: u32 = 1 << 6;
    pub const AMMO: u32 = 1 << 7;
    pub const MODEL: u32 = 1 << 8;
    pub const COLLISION: u32 = 1 << 9;
    pub const CAMERA: u32 = 1 << 10;
    pub const VEHICLE: u32 = 1 << 11;
    pub const FROZEN: u32 = 1 << 12;
    /// The player's money.
    pub const MONEY: u32 = 1 << 13;
    /// The player may fly.
    pub const FLIGHT: u32 = 1 << 14;
    /// The player fights by other rules than usual.
    pub const COMBAT: u32 = 1 << 15;
    /// Every one: what was done is not known more closely.
    pub const ALL: u32 = (1 << 16) - 1;
}

wire_enum! {
    /// What a game asked that the server answered.
    Asked {
        Hit = 0,
        Explosion = 1,
        Projectile = 2,
        Fire = 3,
        Vehicle = 4,
        Seat = 5,
        Pickup = 6,
        Street = 7,
    }
}

wire_enum! {
    /// Why a packet was not taken at all.
    Refusal {
        /// Too many of them.
        Rate = 0,
        /// It does not read.
        Form = 1,
        /// Not the sender's to say.
        NotTheirs = 2,
        Other = 3,
    }
}

wire_enum! {
    /// What became of a player's seat.
    Stage {
        /// They took a seat, or were there when the anti-cheat started.
        Joined = 0,
        /// Their game reconnected.
        Resumed = 1,
        /// They are in the world.
        Spawned = 2,
        /// They are out of the world until they spawn again.
        Despawned = 3,
        /// Their connection ended; the seat is kept a while.
        Lost = 4,
    }
}

/// Declares the facts: each one's kind (its number, never reused) and its fields, which travel
/// in this order.
macro_rules! facts {
    ($($(#[$about:meta])* $name:ident = $kind:literal {
        $($(#[$each:meta])* $field:ident: $type:ty,)*
    })+) => {
        #[derive(Clone, Debug, PartialEq)]
        pub enum Fact {
            $($(#[$about])* $name { $($(#[$each])* $field: $type,)* },)+
        }

        impl Fact {
            /// The observation's kind.
            pub fn kind(&self) -> u16 {
                match self { $(Self::$name { .. } => $kind,)+ }
            }

            fn body(&self) -> Vec<u8> {
                let mut out = Writer::default();
                match self {
                    $(Self::$name { $($field,)* } => { $($field.write(&mut out);)* })+
                }
                out.finish()
            }

            fn read(kind: u16, body: &[u8]) -> Result<Option<Self>, Malformed> {
                let mut read = Reader::new(body);
                let fact = match kind {
                    $($kind => Self::$name { $($field: Field::read(&mut read)?,)* },)+
                    _ => return Ok(None),
                };
                read.end()?;
                Ok(Some(fact))
            }
        }
    };
}

facts! {
    /// A sample of the player's game, taken or not. Places in metres, `heading` in radians.
    Pose = 1 {
        taken: bool,
        /// Since the sample told before, by when the server received each: a game may send more
        /// often than its samples are told. Of a player not seen in full, since the one received
        /// before.
        gap_ms: u32,
        at: [f32; 3],
        heading: f32,
        velocity: [f32; 3],
        flags: u32,
        weapon: u32,
        health: u16,
        max_health: u16,
        /// The health the server keeps.
        kept_health: f32,
        aim: Option<[f32; 3]>,
        /// The model of the vehicle they are in.
        vehicle: Option<u64>,
    }
    /// What the player's game said of the shared entities it simulates, over about a second.
    Simulated = 2 {
        entities: u32,
        longest_step: f32,
        greatest_speed: f32,
        raised: u32,
        lowered: u32,
    }
    /// A packet of the player's game that is the server's own to judge, as it came. Never chat,
    /// a page's words or what a resource's code reported.
    Packet = 3 { body: Vec<u8>, }
    /// The server's answer to one it did not take: a neutral code of its rules. One answered at
    /// once is told right before its packet.
    Answered = 4 { what: Asked, target: u64, code: u32, }
    /// A packet that was not taken at all, and its size.
    Refused = 5 { reason: Refusal, size: u32, }
    /// The server hurt the player.
    Harm = 6 {
        attacker: u64,
        weapon: u32,
        amount: f32,
        health: f32,
        died: bool,
        bone: u32,
    }
    /// The player's game called back a resource's page. Names are keys ([`name_key`]).
    Callback = 7 {
        resource: u64,
        name: u64,
        /// The resource answers calls of this name.
        known: bool,
        /// The resource says its page never makes this call.
        tripwire: bool,
        size: u32,
    }
    /// The server, or a resource through it, did something to the player just now.
    Expected = 8 {
        effects: u32,
        /// How long it goes on by itself, without the connection's delay.
        lasts_ms: u32,
        place: Option<[f32; 3]>,
    }
    /// Something with these effects began (`on`) or ended for the player: `key` names it.
    Holding = 9 {
        key: u64,
        effects: u32,
        on: bool,
        /// A resource or an admin said so (`AntiCheat.Exempt`), rather than it following from
        /// what the server did.
        stated: bool,
    }
    /// The player's connection, once a second.
    Link = 10 { round_trip_ms: u32, longest_gap_ms: u32, samples: u32, missed: u32, }
    /// The server began or stopped showing the player another one.
    Shown = 11 { target: u64, shown: bool, }
    /// The player's seat.
    Seat = 12 {
        stage: Stage,
        connection: u32,
        /// Their profile on this server; 0 without one.
        account: u64,
        /// A session of ROME VI's own tests: it is not recorded.
        test: bool,
    }
    /// Words of the anti-cheat on the player's PC.
    Note = 13 { body: Vec<u8>, }
    /// The player's game says a resource's code there had these effects.
    ScriptEffect = 14 {
        resource: u64,
        effects: u32,
        /// Code of that resource was running there.
        running: bool,
    }
    /// One of the server's rules found something of the player's outside its bounds, `count`
    /// times: `rule` is its setting's name, as a key ([`name_key`]).
    Found = 15 {
        rule: u64,
        /// It was refused; otherwise it was taken.
        refused: bool,
        count: u32,
    }
}

impl Fact {
    /// The observation of this fact, about the player of seat `player`, at `at` (the server's
    /// clock).
    pub fn observed(&self, player: u64, at: u64) -> Observation {
        Observation {
            kind: self.kind(),
            at,
            player,
            body: self.body(),
        }
    }

    /// The fact an observation holds; none for a kind this crate does not know.
    pub fn of(observation: &Observation) -> Result<Option<Self>, Malformed> {
        Self::read(observation.kind, &observation.body)
    }
}

/// A name (a resource's, a callback's) as facts carry it: a 64-bit FNV-1a hash of its bytes.
pub fn name_key(name: &str) -> u64 {
    /// The offset basis and the prime of 64-bit FNV-1a.
    const BASIS: u64 = 0xCBF2_9CE4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01B3;
    name.bytes().fold(BASIS, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(PRIME)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples() -> Vec<Fact> {
        vec![
            Fact::Pose {
                taken: true,
                gap_ms: 50,
                at: [1.0, -2.0, 3.5],
                heading: 90.0,
                velocity: [0.0, 1.0, 0.0],
                flags: 7,
                weapon: 9,
                health: 180,
                max_health: 200,
                kept_health: 179.5,
                aim: Some([4.0, 5.0, 6.0]),
                vehicle: None,
            },
            Fact::Simulated {
                entities: 3,
                longest_step: 1.5,
                greatest_speed: 30.0,
                raised: 0,
                lowered: 1,
            },
            Fact::Packet {
                body: b"{}".to_vec(),
            },
            Fact::Answered {
                what: Asked::Hit,
                target: 2,
                code: 4,
            },
            Fact::Refused {
                reason: Refusal::Rate,
                size: 90,
            },
            Fact::Harm {
                attacker: 1,
                weapon: 2,
                amount: 3.0,
                health: 4.0,
                died: false,
                bone: 5,
            },
            Fact::Callback {
                resource: 1,
                name: 2,
                known: true,
                tripwire: false,
                size: 3,
            },
            Fact::Expected {
                effects: effect::MOVES | effect::HEALTH,
                lasts_ms: 10,
                place: Some([1.0; 3]),
            },
            Fact::Holding {
                key: 1,
                effects: effect::ALL,
                on: true,
                stated: true,
            },
            Fact::Link {
                round_trip_ms: 40,
                longest_gap_ms: 60,
                samples: 20,
                missed: 1,
            },
            Fact::Shown {
                target: 8,
                shown: true,
            },
            Fact::Seat {
                stage: Stage::Joined,
                connection: 3,
                account: 4,
                test: true,
            },
            Fact::Note { body: vec![1, 2] },
            Fact::ScriptEffect {
                resource: 5,
                effects: effect::VELOCITY,
                running: true,
            },
            Fact::Found {
                rule: 6,
                refused: true,
                count: 7,
            },
        ]
    }

    #[test]
    fn every_fact_comes_back_as_it_went_and_has_a_kind_of_its_own() {
        let mut kinds = std::collections::BTreeSet::new();
        for fact in samples() {
            assert!(kinds.insert(fact.kind()), "{fact:?}");
            let bytes = fact.observed(12, 34).encode().unwrap();
            let read = Observation::decode(&bytes).unwrap();
            assert_eq!((read.player, read.at), (12, 34));
            assert_eq!(Fact::of(&read), Ok(Some(fact)));
        }
        assert!(kinds.into_iter().eq(1..=15), "a sample of each kind");
    }

    #[test]
    fn a_kind_not_known_is_skipped_and_a_body_that_does_not_read_is_refused() {
        let mut observation = samples()[0].observed(1, 2);
        observation.body.pop();
        assert_eq!(Fact::of(&observation), Err(Malformed::Form));
        observation.body.extend([0, 0]);
        assert_eq!(Fact::of(&observation), Err(Malformed::Form));
        observation.kind = u16::MAX;
        assert_eq!(Fact::of(&observation), Ok(None));
    }

    #[test]
    fn a_name_s_key_is_fnv_1a() {
        assert_eq!(name_key(""), 0xCBF2_9CE4_8422_2325);
        assert_eq!(name_key("a"), 0xAF63_DC4C_8601_EC8C);
    }
}
