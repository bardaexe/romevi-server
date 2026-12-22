// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How a resource changed the way one vehicle drives (protocol 40), in percent of what its model
//! does. Every game puts it on its copy, so it holds for whoever drives.

/// The most a resource may add to a vehicle's power.
pub const MAX_POWER: u8 = 200;
/// The least and the most of its top speed: past them the game itself takes no notice.
pub const TOP_SPEED: std::ops::RangeInclusive<i8> = -90..=100;
/// The least and the most of its grip.
pub const GRIP: std::ops::RangeInclusive<i8> = -100..=100;

/// What is changed; all 0 for a vehicle that drives as its model does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Handling {
    /// How much stronger its engine pulls, in percent.
    pub power: u8,
    /// How much faster or slower it can go, in percent.
    pub top_speed: i8,
    /// Its tyres' state: below 0 they hold as if wet and worn, up to -100; above 0 they lose
    /// less in the rain.
    pub grip: i8,
}

impl Handling {
    /// Whether every part is within its limits.
    pub fn valid(&self) -> bool {
        self.power <= MAX_POWER && TOP_SPEED.contains(&self.top_speed) && GRIP.contains(&self.grip)
    }

    /// How much farther than an ordinary vehicle it may get in the same time.
    pub fn faster(&self) -> f32 {
        const PERCENT: f32 = 100.0;
        1.0 + f32::from(self.top_speed.max(0)) / PERCENT
    }
}
