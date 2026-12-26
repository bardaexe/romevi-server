// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The 8x8 forward DCT of a block (T.81 A.3.3), by the fast factorisation of Arai, Agui and
//! Nakajima (1988): each row, then each column, goes through five multiplications and some sums.
//! Its outputs are the true coefficients times a known factor per coefficient, which is folded
//! into the quantisation ([`Quantiser`]), so no extra multiplication is spent per coefficient.

/// cos(4π/16), √½.
const COS_4: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// cos(6π/16).
const COS_6: f32 = 0.382_683_43;
/// cos(2π/16) − cos(6π/16).
const COS_2_LESS_COS_6: f32 = 0.541_196_1;
/// cos(2π/16) + cos(6π/16).
const COS_2_PLUS_COS_6: f32 = 1.306_563;
/// The factor output `k` of the one-dimensional transform carries beside the true coefficient:
/// 1 for `k` = 0, else √2·cos(kπ/16).
const SCALE: [f32; 8] = [
    1.0,
    1.387_039_8,
    1.306_563,
    1.175_875_6,
    1.0,
    0.785_694_96,
    0.541_196_1,
    0.275_899_38,
];
/// The two-dimensional transform's own factor: T.81's FDCT has ¼·C(u)·C(v), the factorisation
/// leaves 8 times that.
const TWO_DIMENSIONS: f32 = 8.0;

/// Eight samples `step` apart in `block`, from `start`, transformed in place.
fn line(block: &mut [f32; 64], start: usize, step: usize) {
    let at = |k: usize| start + k * step;
    let x = |k: usize| block[at(k)];
    // The first butterflies: sums and differences of mirrored samples.
    let (sum07, diff07) = (x(0) + x(7), x(0) - x(7));
    let (sum16, diff16) = (x(1) + x(6), x(1) - x(6));
    let (sum25, diff25) = (x(2) + x(5), x(2) - x(5));
    let (sum34, diff34) = (x(3) + x(4), x(3) - x(4));
    // The even outputs, from the sums.
    let (outer, inner) = (sum07 + sum34, sum16 + sum25);
    let (outer_diff, inner_diff) = (sum07 - sum34, sum16 - sum25);
    block[at(0)] = outer + inner;
    block[at(4)] = outer - inner;
    let turned = (inner_diff + outer_diff) * COS_4;
    block[at(2)] = outer_diff + turned;
    block[at(6)] = outer_diff - turned;
    // The odd outputs, from the differences: one rotation shared by two of them.
    let first = diff34 + diff25;
    let middle = (diff25 + diff16) * COS_4;
    let last = diff16 + diff07;
    let shared = (first - last) * COS_6;
    let low = COS_2_LESS_COS_6 * first + shared;
    let high = COS_2_PLUS_COS_6 * last + shared;
    let (plus, minus) = (diff07 + middle, diff07 - middle);
    block[at(5)] = minus + low;
    block[at(3)] = minus - low;
    block[at(1)] = plus + high;
    block[at(7)] = plus - high;
}

/// Transforms `block` (row after row) in place: each coefficient comes out times
/// [`Quantiser`]'s factor for it.
pub(super) fn forward(block: &mut [f32; 64]) {
    for row in 0..8 {
        line(block, row * 8, 1);
    }
    for column in 0..8 {
        line(block, column, 8);
    }
}

/// A quantisation table with the transform's factors folded in: what to multiply each output of
/// [`forward`] by to get its quantised coefficient.
pub(super) struct Quantiser {
    pub(super) multipliers: [f32; 64],
}

impl Quantiser {
    /// For the quantisation table `divisors` (row after row).
    pub(super) fn new(divisors: &[u8; 64]) -> Self {
        let mut multipliers = [0f32; 64];
        for (index, multiplier) in multipliers.iter_mut().enumerate() {
            let factor = SCALE[index / 8] * SCALE[index % 8] * TWO_DIMENSIONS;
            *multiplier = 1.0 / (f32::from(divisors[index]) * factor);
        }
        Self { multipliers }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T.81's FDCT (A.3.3) as written, for one coefficient.
    fn reference(samples: &[f32; 64], u: usize, v: usize) -> f32 {
        let weight = |k: usize| {
            if k == 0 {
                std::f32::consts::FRAC_1_SQRT_2
            } else {
                1.0
            }
        };
        let angle = |position: usize, k: usize| {
            ((2 * position + 1) as f32 * k as f32 * std::f32::consts::PI / 16.0).cos()
        };
        let mut sum = 0.0;
        for y in 0..8 {
            for x in 0..8 {
                sum += samples[y * 8 + x] * angle(x, u) * angle(y, v);
            }
        }
        weight(u) * weight(v) * sum / 4.0
    }

    #[test]
    fn the_fast_transform_is_the_standards_with_its_factors() {
        let mut samples = [0f32; 64];
        for (index, sample) in samples.iter_mut().enumerate() {
            *sample = ((index * 37 + 11) % 255) as f32 - 128.0;
        }
        let mut block = samples;
        forward(&mut block);
        let unit = Quantiser::new(&[1; 64]);
        for v in 0..8 {
            for u in 0..8 {
                let fast = block[v * 8 + u] * unit.multipliers[v * 8 + u];
                let slow = reference(&samples, u, v);
                assert!(
                    (fast - slow).abs() < 0.01,
                    "({u}, {v}): {fast} against {slow}"
                );
            }
        }
    }
}
