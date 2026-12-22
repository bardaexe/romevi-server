// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a game takes of the attribute ranks it is told.

use super::AttributeRanks;

#[test]
fn attribute_ranks_out_of_range_are_left_out() {
    let told = AttributeRanks {
        ranks: vec![(0, 0), (40, 100), (41, 50), (12, 101)],
    };
    assert_eq!(told.checked(), vec![(0, 0), (40, 100)]);
}
