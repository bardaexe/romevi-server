// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The boxes resources' maps fill, as the server says them (`Order::MapBounds`): kept for the
//! parts of the framework that let the game's own rules reach a map outside its world.
//!
//! The server sends the whole list each time one changes, and when the player spawns while any
//! is kept; each list replaces the one before. The session ending forgets them. Nothing here
//! changes the game.

use std::sync::Mutex;

use romevi_session::Order;
use romevi_session::order::MapBox;

/// The boxes the server declared last, each checked to be a box on the map.
static DECLARED: Mutex<Vec<MapBox>> = Mutex::new(Vec::new());

fn declared_now() -> std::sync::MutexGuard<'static, Vec<MapBox>> {
    DECLARED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// From the session thread: the server's map bounds orders of one turn; the last one holds.
pub(crate) fn orders(received: &[Order]) {
    let last = received.iter().rev().find_map(|order| match order {
        Order::MapBounds(bounds) => Some(bounds.checked()),
        _ => None,
    });
    if let Some(boxes) = last {
        *declared_now() = boxes;
    }
}

/// The boxes resources' maps fill now; empty when no running resource declared one.
#[allow(
    dead_code,
    reason = "nothing reads the boxes until the game's own rules reach far maps"
)]
pub(crate) fn declared() -> Vec<MapBox> {
    declared_now().clone()
}

/// The session ended: no map is declared any more.
pub(crate) fn clear() {
    declared_now().clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::order::MapBounds;

    const ISLAND: MapBox = [[27_000.0, -29_000.0, -50.0], [29_500.0, -26_000.0, 800.0]];
    const REEF: MapBox = [[-29_000.0, 20_000.0, -100.0], [-28_000.0, 21_000.0, 50.0]];

    fn bounds(boxes: Vec<MapBox>) -> Order {
        Order::MapBounds(MapBounds { boxes })
    }

    #[test]
    fn each_list_replaces_the_one_before_and_a_session_end_forgets_them() {
        clear();
        orders(&[bounds(vec![ISLAND])]);
        assert_eq!(declared(), [ISLAND]);
        let upside_down = [[0.0, 0.0, 10.0], [5.0, 5.0, 0.0]];
        orders(&[bounds(vec![ISLAND]), bounds(vec![REEF, upside_down])]);
        assert_eq!(declared(), [REEF], "the last list, checked");
        orders(&[]);
        assert_eq!(declared(), [REEF], "no order: kept");
        orders(&[bounds(Vec::new())]);
        assert!(declared().is_empty());
        orders(&[bounds(vec![ISLAND])]);
        clear();
        assert!(declared().is_empty());
    }
}
