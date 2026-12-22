// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's orders the assets take, read on the session thread.

use romevi_session::order::Order;

/// The server's replacement map of textures: the last one of these orders is the whole map.
pub fn orders(received: &[Order]) {
    let last = received.iter().rev().find_map(|order| match order {
        Order::TextureReplacements(map) => Some(map),
        _ => None,
    });
    if let Some(map) = last {
        super::textures::map(&map.entries);
    }
}
