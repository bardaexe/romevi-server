// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's orders for the local player read on the session thread, and the answers to
//! send.

use std::collections::VecDeque;
use std::sync::Mutex;

use romevi_game::spawn::Creation;
use romevi_session::resource::Event;
use serde_json::{Value, json};

pub(super) const SPAWN: &str = "romevi:spawn";

pub(super) const SPAWNED: &str = "romevi:spawned";

pub(super) const TELEPORT: &str = "romevi:teleport";

pub(super) const GIVE_WEAPON: &str = "romevi:giveWeapon";

pub(super) const ARMOUR: &str = "romevi:armour";

/// Orders kept for the next frame; the server sends one at a time.
pub(super) const KEPT: usize = 16;

/// The most armour an order gives.
const MAX_ARMOUR: i64 = 1000;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Order {
    Spawn {
        position: [f64; 3],
        /// Radians, as the server keeps headings.
        heading: f64,
        token: String,
    },
    Teleport {
        position: [f64; 3],
    },
    /// A `WEAPONSPEC_` key: given, then put in hand.
    Weapon {
        weapon: u32,
    },
    Armour {
        amount: i64,
    },
}

pub(super) static ORDERS: Mutex<VecDeque<Order>> = Mutex::new(VecDeque::new());

pub(super) static DONE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The weapon being given to this game's player: the game's give task, the weapon, the ped.
pub(super) static GIVING: Mutex<Option<(Creation, u32, Value)>> = Mutex::new(None);

/// When an order that waits was last logged, so a wait shows in the log every few seconds,
/// not every frame.
pub(super) static WAIT_LOGGED: Mutex<Option<std::time::Instant>> = Mutex::new(None);

pub(super) const WAIT_LOG_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

pub(super) fn read(event: &Event) -> Option<Order> {
    let number = |value: &Value| value.as_f64().filter(|n| n.is_finite());
    match (event.name.as_str(), event.args.as_slice()) {
        (SPAWN, [place, Value::String(token)]) => Some(Order::Spawn {
            position: [
                number(place.get("x")?)?,
                number(place.get("y")?)?,
                number(place.get("z")?)?,
            ],
            heading: number(place.get("heading")?)?,
            token: token.clone(),
        }),
        (TELEPORT, [Value::Array(coords)]) if coords.len() == 3 => Some(Order::Teleport {
            position: [
                number(&coords[0])?,
                number(&coords[1])?,
                number(&coords[2])?,
            ],
        }),
        (GIVE_WEAPON, [weapon]) => Some(Order::Weapon {
            weapon: u32::try_from(weapon.as_u64()?)
                .ok()
                .filter(|key| *key != 0)?,
        }),
        (ARMOUR, [amount]) => Some(Order::Armour {
            amount: amount.as_i64()?.clamp(0, MAX_ARMOUR),
        }),
        _ => None,
    }
}

/// From the session thread: the events of one synchronisation.
pub fn orders(events: &[Event]) {
    let Ok(mut orders) = ORDERS.lock() else {
        return;
    };
    for order in events.iter().filter_map(read) {
        match &order {
            Order::Spawn { .. } => tracing::info!("the server orders a spawn"),
            Order::Teleport { .. } => tracing::info!("the server orders a teleport"),
            Order::Weapon { weapon } => {
                tracing::info!("the server gives this player weapon {weapon:08X}");
            }
            Order::Armour { amount } => {
                tracing::info!("the server sets this player's armour: {amount}")
            }
        }
        if orders.len() == KEPT {
            orders.pop_front();
        }
        orders.push_back(order);
    }
}

/// For the session thread: the events that tell the server its spawns were carried out.
pub fn answers() -> Vec<Event> {
    DONE.lock()
        .map(|mut done| std::mem::take(&mut *done))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|token| Event::new(SPAWNED, vec![json!(token)]).ok())
        .collect()
}

/// The session ended: orders of that server are void.
pub fn clear() {
    if let Ok(mut orders) = ORDERS.lock() {
        orders.clear();
    }
    if let Ok(mut done) = DONE.lock() {
        done.clear();
    }
    if let Ok(mut giving) = GIVING.lock() {
        *giving = None;
    }
}
