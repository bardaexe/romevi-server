// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How far each kind of entity is seen, and its share of a view's room.
use romevi_session::entity::Kind;

use super::{ENTITY_ENTER_RADIUS, ENTITY_LEAVE_RADIUS};

/// The radii an entity of `kind` enters a view within and leaves it beyond.
pub(crate) const fn radii(kind: Kind) -> (f32, f32) {
    match kind {
        Kind::Vehicle => (ENTITY_ENTER_RADIUS, ENTITY_LEAVE_RADIUS),
        Kind::Ped => (200.0, 225.0),
        Kind::Object => (150.0, 175.0),
    }
}

/// The share of a view's entity room, in percent, a kind fills before the others' leftovers.
pub(crate) const fn budget(kind: Kind) -> usize {
    match kind {
        Kind::Vehicle => 40,
        Kind::Ped => 35,
        Kind::Object => 25,
    }
}
