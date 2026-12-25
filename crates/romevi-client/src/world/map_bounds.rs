// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The boxes resources' maps fill, as the server says them (`Order::MapBounds`), and the game's
//! own rules that end at the edge of its world held off for them.
//!
//! The server sends the whole list each time one changes, and when the player spawns while any
//! is kept; each list replaces the one before. Once a frame the game's reach for thrown and fired
//! things and its out-of-bounds watcher are brought to the boxes that reach outside the game's
//! world (`romevi_game::guards::far_world`), or back to the game's own. The session ending and a
//! switch to another server forget the boxes, and everything goes back.

use std::sync::Mutex;

use romevi_session::Order;
use romevi_session::order::MapBox;

use romevi_game::image::Image;

use crate::game::Game;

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

/// The session ended: no map is declared any more (the game's rules go back at the next frame).
pub(crate) fn clear() {
    declared_now().clear();
}

/// Once a frame, on the game's main thread: the game's own rules brought to the boxes.
pub(crate) fn tick(image: &Image) {
    romevi_game::guards::far_world::step(image, &declared());
}

/// A switch leaves the server: the boxes are forgotten and the game's rules go back now.
pub(crate) fn leave(game: &Game) {
    clear();
    tick(game.image());
}

/// Whether the game's rules are still changed for a server's map.
pub(crate) fn holds() -> bool {
    romevi_game::guards::far_world::holds()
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
