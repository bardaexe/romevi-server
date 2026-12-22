// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 1535, commit
// cccd15af: `mods/sixm/src/online/native_settings.rs` (a switch's and a gauge's reference taken
// from a row of the game's own). Changed by the ROME VI contributors, 2026: a gauge is taken from
// any tab when it has eleven steps, by the lowest, the highest and the step the game keeps in it,
// its numbers are read by its class instead of guessed from its value, and nothing is kept on
// disk.

//! What the game's own switches and gauges are made from: a reference to a setting. One is copied
//! from a row the game made, the first time it fills a tab that has one, and ours are made from
//! the copy with the place of a value of our own.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use super::code::{
    GAUGE_CLASSES, GAUGE_HIGHEST, GAUGE_LOWEST, GAUGE_STEP, REFERENCE_BYTES, REFERENCE_VALUE,
    ROW_REFERENCE, ROW_STATE, SWITCH_CLASS,
};
use super::memory::Memory;

/// A reference's words.
const WORDS: usize = REFERENCE_BYTES / size_of::<u64>();
/// Which of them is the value's place.
const VALUE_WORD: usize = REFERENCE_VALUE / size_of::<u64>();
/// The steps between a gauge's lowest and highest value that ours have too.
pub(super) const STEPS: u8 = 10;

/// A reference of the game's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Reference([u64; WORDS]);

impl Reference {
    /// The same, with its value at `place`.
    pub fn at_place(&self, place: u64) -> [u64; WORDS] {
        let mut words = self.0;
        words[VALUE_WORD] = place;
        words
    }
}

/// How a gauge keeps its value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Scale {
    /// Whole numbers: the lowest, and what a step adds.
    Whole { lowest: i32, step: i32 },
    /// Decimals.
    Decimal { lowest: f32, step: f32 },
}

impl Scale {
    /// The bytes the game keeps `step` in, from 0 to [`STEPS`].
    pub fn bytes(self, step: u8) -> u64 {
        let step_number = i32::from(step.min(STEPS));
        match self {
            Self::Whole { lowest, step } => u64::from((lowest + step * step_number) as u32),
            Self::Decimal { lowest, step } => {
                u64::from((lowest + step * step_number as f32).to_bits())
            }
        }
    }

    /// The step nearest to what the game keeps in `bytes`.
    pub fn step(self, bytes: u64) -> u8 {
        let kept = bytes as u32;
        let steps = match self {
            Self::Whole { lowest, step } => {
                (f64::from(kept as i32) - f64::from(lowest)) / f64::from(step)
            }
            Self::Decimal { lowest, step } => {
                f64::from(f32::from_bits(kept) - lowest) / f64::from(step)
            }
        };
        // A number that is none becomes 0.
        steps.round().clamp(0.0, f64::from(STEPS)) as u8
    }
}

/// A reference that was taken: whole once `taken` is not 0.
struct Kept {
    words: [AtomicU64; WORDS],
    /// A gauge's scale: its kind, its lowest value and its step.
    scale: [AtomicU32; 3],
    taken: AtomicU32,
}

/// The two kinds of a scale, and of a reference that is being written.
const WHOLE: u32 = 1;
const DECIMAL: u32 = 2;
const NOT_TAKEN: u32 = 0;
const TAKING: u32 = 1;
const TAKEN: u32 = 2;

static SWITCH: Kept = Kept::new();
static GAUGE: Kept = Kept::new();

impl Kept {
    const fn new() -> Self {
        Self {
            words: [const { AtomicU64::new(0) }; WORDS],
            scale: [const { AtomicU32::new(0) }; 3],
            taken: AtomicU32::new(NOT_TAKEN),
        }
    }

    fn ready(&self) -> bool {
        self.taken.load(Ordering::Acquire) == TAKEN
    }

    fn reference(&self) -> Option<Reference> {
        self.ready().then(|| {
            Reference(std::array::from_fn(|index| {
                self.words[index].load(Ordering::Relaxed)
            }))
        })
    }

    /// Keep a reference, once.
    fn take(&self, reference: Reference, scale: Option<Scale>) {
        let first =
            self.taken
                .compare_exchange(NOT_TAKEN, TAKING, Ordering::Relaxed, Ordering::Relaxed);
        if first.is_err() {
            return;
        }
        for (place, word) in self.words.iter().zip(reference.0) {
            place.store(word, Ordering::Relaxed);
        }
        let numbers = match scale {
            Some(Scale::Whole { lowest, step }) => [WHOLE, lowest as u32, step as u32],
            Some(Scale::Decimal { lowest, step }) => [DECIMAL, lowest.to_bits(), step.to_bits()],
            None => [0; 3],
        };
        for (place, number) in self.scale.iter().zip(numbers) {
            place.store(number, Ordering::Relaxed);
        }
        self.taken.store(TAKEN, Ordering::Release);
    }
}

/// The switch's reference, once the game made one.
pub(super) fn switch() -> Option<Reference> {
    SWITCH.reference()
}

/// The gauge's.
pub(super) fn gauge() -> Option<Reference> {
    GAUGE.reference()
}

/// How the gauge keeps its value, once there is one.
pub(super) fn scale() -> Option<Scale> {
    if !GAUGE.ready() {
        return None;
    }
    let [kind, lowest, step] = [0, 1, 2].map(|index| GAUGE.scale[index].load(Ordering::Relaxed));
    match kind {
        WHOLE => Some(Scale::Whole {
            lowest: lowest as i32,
            step: step as i32,
        }),
        DECIMAL => Some(Scale::Decimal {
            lowest: f32::from_bits(lowest),
            step: f32::from_bits(step),
        }),
        _ => None,
    }
}

/// Whether both were taken: nothing is looked at any more.
pub(super) fn complete() -> bool {
    SWITCH.ready() && GAUGE.ready()
}

/// The scale of the gauge at `row`, when it has [`STEPS`] steps.
fn scale_of(memory: &impl Memory, class: u64, row: u64) -> Option<Scale> {
    let field = |offset: u64| memory.u32(row + offset);
    let (lowest, highest) = (field(GAUGE_LOWEST)?, field(GAUGE_HIGHEST)?);
    let step = field(GAUGE_STEP)?;
    let [signed, unsigned, decimal, _one_of_several] = GAUGE_CLASSES;
    if class == signed || class == unsigned {
        let (lowest, highest, step) = (lowest as i32, highest as i32, step as i32);
        let fits = step > 0 && highest.checked_sub(lowest)? == step.checked_mul(STEPS.into())?;
        return fits.then_some(Scale::Whole { lowest, step });
    }
    if class == decimal {
        /// How far the steps may be from ten: decimals are not exact.
        const CLOSE: f32 = 0.01;
        let [lowest, highest, step] = [lowest, highest, step].map(f32::from_bits);
        let steps = (highest - lowest) / step;
        let fits = step > 0.0 && (steps - f32::from(STEPS)).abs() < CLOSE;
        return fits.then_some(Scale::Decimal { lowest, step });
    }
    None
}

/// Look at a row the game made: a switch or a gauge like ours that can be used gives its
/// reference, when none was taken yet.
pub(super) fn look(memory: &impl Memory, base: u64, row: u64) {
    let Some(class) = memory
        .u64(row)
        .and_then(|table| table.checked_sub(base))
        .filter(|_| memory.u8(row + ROW_STATE) == Some(0))
    else {
        return;
    };
    let words: Option<[u64; WORDS]> = {
        let word =
            |index: usize| memory.u64(row + ROW_REFERENCE + (index * size_of::<u64>()) as u64);
        match (word(0), word(1), word(2)) {
            (Some(first), Some(second), Some(third)) => Some([first, second, third]),
            _ => None,
        }
    };
    // A reference with no place for its value is not one ours can be made from.
    let Some(reference) = words.filter(|words| words[VALUE_WORD] != 0).map(Reference) else {
        return;
    };
    if class == SWITCH_CLASS {
        SWITCH.take(reference, None);
    } else if let Some(scale) = scale_of(memory, class, row) {
        GAUGE.take(reference, Some(scale));
    }
}

#[cfg(test)]
mod tests {
    use super::super::memory::Made;
    use super::*;

    const BASE: u64 = 0x1_4000_0000;

    fn gauge_row(at: u64, class: u64, numbers: [u32; 3]) -> Made {
        let mut memory = Made::default();
        memory.put_u64(at, BASE + class);
        for word in 0..3 {
            memory.put_u64(at + ROW_REFERENCE + word * 8, 0x100 + word);
        }
        memory.put(at + ROW_STATE, &[0]);
        for (offset, number) in [GAUGE_LOWEST, GAUGE_HIGHEST, GAUGE_STEP]
            .into_iter()
            .zip(numbers)
        {
            memory.put_u32(at + offset, number);
        }
        memory
    }

    fn scale_from(class: u64, numbers: [u32; 3]) -> Option<Scale> {
        const ROW: u64 = 0x1_0000;
        scale_of(&gauge_row(ROW, class, numbers), class, ROW)
    }

    #[test]
    fn only_a_gauge_of_ten_steps_is_like_ours() {
        let [signed, unsigned, decimal, several] = GAUGE_CLASSES;
        assert_eq!(
            scale_from(signed, [0, 10, 1]),
            Some(Scale::Whole { lowest: 0, step: 1 })
        );
        assert_eq!(
            scale_from(signed, [(-50i32) as u32, 50, 10]),
            Some(Scale::Whole {
                lowest: -50,
                step: 10
            })
        );
        assert_eq!(scale_from(unsigned, [0, 100, 1]), None);
        assert_eq!(scale_from(signed, [0, 10, 0]), None);
        assert_eq!(
            scale_from(signed, [i32::MIN as u32, i32::MAX as u32, 1]),
            None
        );
        assert_eq!(scale_from(several, [0, 10, 1]), None);
        let tenth = [0.0f32, 1.0, 0.1].map(f32::to_bits);
        assert_eq!(
            scale_from(decimal, tenth),
            Some(Scale::Decimal {
                lowest: 0.0,
                step: 0.1
            })
        );
        assert_eq!(
            scale_from(decimal, [0.0f32, 1.0, 0.0].map(f32::to_bits)),
            None
        );
        assert_eq!(scale_from(decimal, [f32::NAN; 3].map(f32::to_bits)), None);
    }

    #[test]
    fn every_step_is_read_back_from_its_bytes() {
        for scale in [
            Scale::Whole { lowest: 0, step: 1 },
            Scale::Whole {
                lowest: -50,
                step: 10,
            },
            Scale::Decimal {
                lowest: 0.0,
                step: 0.1,
            },
        ] {
            for step in 0..=STEPS {
                assert_eq!(scale.step(scale.bytes(step)), step, "{scale:?}");
            }
            assert_eq!(scale.bytes(STEPS + 5), scale.bytes(STEPS));
        }
        let decimal = Scale::Decimal {
            lowest: 0.0,
            step: 0.1,
        };
        assert_eq!(decimal.step(f32::NAN.to_bits().into()), 0);
        assert_eq!(decimal.step(f32::MAX.to_bits().into()), STEPS);
    }

    #[test]
    fn the_first_row_that_can_be_used_gives_its_reference() {
        const ROW: u64 = 0x2_0000;
        let class = GAUGE_CLASSES[0];
        let mut memory = gauge_row(ROW, class, [0, 10, 1]);
        memory.put(ROW + ROW_STATE, &[1]);
        look(&memory, BASE, ROW);
        assert_eq!(gauge(), None, "a locked one");
        memory.put(ROW + ROW_STATE, &[0]);
        look(&memory, BASE, ROW);
        let taken = gauge().expect("taken");
        assert_eq!(taken.at_place(0x900), [0x100, 0x101, 0x900]);
        assert_eq!(scale(), Some(Scale::Whole { lowest: 0, step: 1 }));
        look(&gauge_row(ROW, class, [0, 20, 2]), BASE, ROW);
        assert_eq!(scale(), Some(Scale::Whole { lowest: 0, step: 1 }));
        assert!(switch().is_none() && !complete());
    }
}
