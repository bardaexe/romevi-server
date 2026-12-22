// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's visible damage (protocol 28), as bits of [`crate::entity::Body::damage`]: the
//! windows broken, the doors broken off and the tyres burst. The game that simulates a vehicle
//! reads them and reports them with its body; the server keeps them with the body and the views
//! carry them; every other game brings its copy to them. Dents cannot be read: a copy follows
//! them by the body's health, and is repaired when its body is whole again.
//!
//! What both ends decide by these bits is here, so it is tested once: what a simulating game
//! sends of what it read ([`sent`], [`lacking`]) and what a copy does to follow ([`follow`]).

/// The windows a vehicle's damage carries: the game's windows 0 to 7, from bit 0.
pub const WINDOWS: u8 = 8;
/// The doors it carries, numbered as [`crate::entity::door`] numbers them.
pub const DOORS: u8 = crate::entity::door::COUNT;
/// The first door's bit.
pub const DOORS_AT: u8 = WINDOWS;
/// The tyres it carries: the game's wheels 0 to 5 (front left, front right, the middle pair of a
/// six-wheeler, rear left, rear right: as the game numbers them, which needs checking on each
/// kind of vehicle).
pub const TYRES: u8 = 6;
/// The first tyre's bit.
pub const TYRES_AT: u8 = DOORS_AT + DOORS;
/// Every bit this protocol knows; others are dropped when a body is read.
pub const KNOWN: u32 = (1 << (TYRES_AT + TYRES)) - 1;
/// The window bits.
pub const WINDOW_BITS: u32 = (1 << WINDOWS) - 1;

/// The body health at and above which a vehicle counts as whole: no dents to repair.
pub const WHOLE_BODY: f32 = 990.0;

/// The bit of window `index`.
pub const fn window(index: u8) -> u32 {
    1 << index
}

/// The bit of door `index`.
pub const fn door(index: u8) -> u32 {
    1 << (DOORS_AT + index)
}

/// The bit of tyre `index`.
pub const fn tyre(index: u8) -> u32 {
    1 << (TYRES_AT + index)
}

/// The indexes of the windows, doors and tyres set in `damage`, each in order.
pub fn parts(damage: u32) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let windows = (0..WINDOWS)
        .filter(|&index| damage & window(index) != 0)
        .collect();
    let doors = (0..DOORS)
        .filter(|&index| damage & door(index) != 0)
        .collect();
    let tyres = (0..TYRES)
        .filter(|&index| damage & tyre(index) != 0)
        .collect();
    (windows, doors, tyres)
}

/// What a vehicle lacks, as a simulating game learns it: what reads broken (`read`) that the
/// server does not have as damage (`known`). Some models read windows they do not have as
/// broken; learnt when the game takes the vehicle over and once its body is whole again after a
/// repair (the game mends a body a moment after it is repaired, so it is read then).
pub fn lacking(read: u32, known: u32) -> u32 {
    read & !known & KNOWN
}

/// What a simulating game sends of what it read, and what it still lacks: a part it lacks is
/// not sent, or a copy would never count as repaired; once that part reads intact it leaves
/// `lacks`, so breaking it later is sent.
pub fn sent(read: u32, lacks: u32) -> (u32, u32) {
    let lacks = lacks & read;
    (read & !lacks & KNOWN, lacks)
}

/// What a copy has been brought to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// The parts broken on it.
    pub parts: u32,
    /// It followed a body below [`WHOLE_BODY`]: it may have dents.
    pub dented: bool,
}

/// What a copy does to follow its vehicle's damage this time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// Repair it first: a part it shows broken is whole now, or the vehicle is whole again.
    pub repair: bool,
    /// Then break these parts.
    pub breaks: u32,
}

/// How a copy brought to `applied` follows `wanted` with a body of `body`: what to do, and what
/// it has been brought to after. A repair is the game's own whole repair, so a part still
/// broken is broken again after it.
pub fn follow(applied: Applied, wanted: u32, body: f32) -> (Step, Applied) {
    let wanted = wanted & KNOWN;
    let dented = body < WHOLE_BODY;
    let whole = wanted == 0 && !dented;
    let mended = applied.parts & !wanted != 0;
    let repair = mended || (whole && (applied.parts != 0 || applied.dented));
    let breaks = if repair {
        wanted
    } else {
        wanted & !applied.parts
    };
    let after = Applied {
        parts: wanted,
        dented: dented || (applied.dented && !repair),
    };
    (Step { repair, breaks }, after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bits_are_apart_and_known() {
        assert_eq!(window(7), 1 << 7);
        assert_eq!(door(0), 1 << 8);
        assert_eq!(tyre(0), 1 << 14);
        assert_eq!(KNOWN, (1 << 20) - 1);
        assert_eq!(WINDOW_BITS & door(0), 0);
        let (windows, doors, tyres) = parts(window(1) | door(5) | tyre(2) | 1 << 25);
        assert_eq!((windows, doors, tyres), (vec![1], vec![5], vec![2]));
    }

    #[test]
    fn a_part_the_car_lacks_is_not_sent_until_it_reads_intact() {
        // A fresh car reads windows 4 and 5 broken: it has none there.
        let lacks = lacking(window(4) | window(5), 0);
        assert_eq!(sent(window(4) | window(5), lacks), (0, lacks));
        // A real window broken is sent; the lacking ones still are not.
        let read = window(0) | window(4) | window(5);
        assert_eq!(sent(read, lacks), (window(0), lacks));
        // Window 4 reads intact: it was there after all, and breaking it later is sent.
        let (_, lacks) = sent(window(5), lacks);
        assert_eq!(sent(window(4) | window(5), lacks), (window(4), window(5)));
    }

    #[test]
    fn what_the_server_has_as_damage_is_never_learnt_as_lacking() {
        // Taken over with window 1 broken by the server's word, and 6 that the model lacks.
        assert_eq!(lacking(window(1) | window(6), window(1)), window(6));
    }

    #[test]
    fn a_copy_breaks_only_what_is_new() {
        let start = Applied::default();
        let (step, applied) = follow(start, window(2), 1000.0);
        assert_eq!(
            step,
            Step {
                repair: false,
                breaks: window(2)
            }
        );
        let (step, applied) = follow(applied, window(2) | tyre(0), 1000.0);
        assert_eq!(
            step,
            Step {
                repair: false,
                breaks: tyre(0)
            }
        );
        let (step, _) = follow(applied, window(2) | tyre(0), 1000.0);
        assert_eq!(step, Step::default());
    }

    #[test]
    fn a_part_mended_repairs_the_copy_and_breaks_the_rest_again() {
        let applied = Applied {
            parts: window(2) | door(1),
            dented: true,
        };
        let (step, after) = follow(applied, door(1), 600.0);
        assert_eq!(
            step,
            Step {
                repair: true,
                breaks: door(1)
            }
        );
        assert_eq!(
            after,
            Applied {
                parts: door(1),
                dented: true
            }
        );
    }

    #[test]
    fn a_copy_only_dented_is_repaired_when_the_body_is_whole_again() {
        let (step, applied) = follow(Applied::default(), 0, 700.0);
        assert_eq!(step, Step::default());
        assert!(applied.dented);
        let (step, applied) = follow(applied, 0, 700.0);
        assert_eq!(step, Step::default());
        let (step, applied) = follow(applied, 0, 1000.0);
        assert_eq!(
            step,
            Step {
                repair: true,
                breaks: 0
            }
        );
        assert_eq!(applied, Applied::default());
        // An undamaged copy of an undamaged car is never repaired.
        assert_eq!(follow(applied, 0, 1000.0).0, Step::default());
    }

    #[test]
    fn bits_this_protocol_does_not_know_are_never_followed() {
        let (step, applied) = follow(Applied::default(), 1 << 30, 1000.0);
        assert_eq!(step, Step::default());
        assert_eq!(applied, Applied::default());
    }
}
