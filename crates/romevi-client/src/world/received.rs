// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the session thread hands on of the server's: its orders to the features, and what exists
//! in this game to the places and the systems.

use romevi_session::Order;

use super::*;

/// The server's orders in `events`, read by each feature that takes some, in this order (the
/// fight's and the blasts' among them: `crate::combat`).
pub(crate) fn orders(received: &[Order]) {
    spawn::orders(received);
    look::orders(received);
    others::orders(received);
    crate::combat::fight::orders(received);
    vehicles::orders(received);
    vehicles::look::orders(received);
    marks::orders(received);
    particles::orders(received);
    peds::orders(received);
    objects::orders(received);
    streets::orders(received);
    crate::combat::blasts::orders(received);
    phone::orders(received);
    phone::model::orders(received);
    animations::orders(received);
    interiors::orders(received);
    attachments::orders(received);
    attributes::orders(received);
    spectate::orders(received);
    others::sit::orders(received);
    money::orders(received);
    map_parts::orders(received);
    map_bounds::orders(received);
    scenery::orders(received);
    condition::orders(received);
    models::orders(received);
    systems::orders(received);
    events::orders(received);
}

/// What exists in this game, from `received`: kept for the main thread by the places and the
/// systems.
pub(crate) fn features(received: &[Order]) {
    let before = crate::platform::features::current();
    if let Err(error) = crate::platform::features::receive(received) {
        tracing::warn!("the server's features were not understood: {error}");
    }
    let after = crate::platform::features::current();
    places::received(before.as_ref(), after.as_ref());
}
