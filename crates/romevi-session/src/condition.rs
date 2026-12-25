// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The parts of a shared vehicle that are broken (protocol 34): doors torn off, tyres burst and
//! windows gone, as bits, and how often the vehicle was repaired.

/// The doors a condition names: 0 to 15, the same sixteen a body has open or shut
/// ([`crate::entity::door`], protocol 42).
pub const DOORS: u8 = crate::entity::door::COUNT;
/// The wheels a condition names. `IS_VEHICLE_TYRE_BURST`'s wheel indexes a table of eight at
/// `+0x66CEA50` whose entries 6 and 7 name the same wheels as 0 and 4 (game build 1.0.2.1).
pub const WHEELS: u8 = 6;
/// The windows a condition names: `IS_VEHICLE_WINDOW_INTACT`'s table at `+0x66CEA70` has twelve
/// (game build 1.0.2.1).
pub const WINDOWS: u8 = 12;

/// The parts of a vehicle that are broken, and how often it was repaired.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VehicleCondition {
    /// Bit n: door n is off. Doors 0 to [`DOORS`] - 1: every bit names one.
    pub doors_off: u16,
    /// Bit n: the tyre of wheel n is burst. Wheels 0 to [`WHEELS`] - 1.
    pub tyres_burst: u8,
    /// Bit n: window n is gone. Windows 0 to [`WINDOWS`] - 1.
    pub windows_gone: u16,
    /// Counts the repairs, wrapping: a game that sees another number repairs its copy first.
    pub repairs: u8,
}

impl VehicleCondition {
    /// Whether every bit names a part there is (every door bit does).
    pub fn valid(&self) -> bool {
        self.tyres_burst >> WHEELS == 0 && self.windows_gone >> WINDOWS == 0
    }

    /// Whether no part is broken.
    pub fn whole(&self) -> bool {
        self.doors_off == 0 && self.tyres_burst == 0 && self.windows_gone == 0
    }

    /// The parts broken here and not in `since`.
    pub fn broke(&self, since: &Self) -> Self {
        Self {
            doors_off: self.doors_off & !since.doors_off,
            tyres_burst: self.tyres_burst & !since.tyres_burst,
            windows_gone: self.windows_gone & !since.windows_gone,
            repairs: self.repairs,
        }
    }

    /// The parts broken here or in `other`, with this one's repairs.
    pub fn with(&self, other: &Self) -> Self {
        Self {
            doors_off: self.doors_off | other.doors_off,
            tyres_burst: self.tyres_burst | other.tyres_burst,
            windows_gone: self.windows_gone | other.windows_gone,
            repairs: self.repairs,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_condition_names_only_parts_there_are() {
        let all = VehicleCondition {
            doors_off: u16::MAX,
            tyres_burst: 0x3F,
            windows_gone: 0xFFF,
            repairs: u8::MAX,
        };
        assert!(all.valid() && !all.whole());
        // Door 15, the last: valid on its own.
        let last_door = VehicleCondition {
            doors_off: 1 << (DOORS - 1),
            ..Default::default()
        };
        assert!(last_door.valid() && !last_door.whole());
        for bad in [
            VehicleCondition {
                tyres_burst: 0x40,
                ..all
            },
            VehicleCondition {
                windows_gone: 0x1000,
                ..all
            },
        ] {
            assert!(!bad.valid(), "{bad:?}");
        }
    }

    #[test]
    fn parts_are_added_and_told_apart_and_the_repairs_kept() {
        let old = VehicleCondition {
            doors_off: 0b01,
            repairs: 3,
            ..Default::default()
        };
        let new = VehicleCondition {
            doors_off: 0b11,
            tyres_burst: 0b100,
            windows_gone: 0b1,
            repairs: 4,
        };
        let broke = new.broke(&old);
        assert_eq!(
            (broke.doors_off, broke.tyres_burst, broke.windows_gone),
            (0b10, 0b100, 0b1)
        );
        assert!(old.broke(&new).whole());
        assert_eq!(old.with(&new), VehicleCondition { repairs: 3, ..new });
    }
}
