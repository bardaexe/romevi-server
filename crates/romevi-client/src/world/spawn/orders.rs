// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's orders for the local player read on the session thread, and the answers to
//! send.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::game::disarm::Taking;
use romevi_game::spawn::Creation;
use romevi_session::order::Spawned;
use serde_json::Value;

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
        /// Radians: which way the player faces there; none keeps the way they face.
        heading: Option<f64>,
    },
    /// A `WEAPONSPEC_` key: given, then put in hand.
    Weapon {
        weapon: u32,
    },
    /// A `WEAPONSPEC_` key: taken out of the player's inventory.
    TakeWeapon {
        weapon: u32,
    },
    Armour {
        amount: i64,
    },
}

pub(super) static ORDERS: Mutex<VecDeque<Order>> = Mutex::new(VecDeque::new());

pub(super) static DONE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The server said a resource holds this player's spawn (`spawnHeld`).
static HELD: AtomicBool = AtomicBool::new(false);

/// Whether the server said a resource holds this player's spawn.
pub(crate) fn held() -> bool {
    HELD.load(Ordering::Acquire)
}

/// The weapon being given to this game's player: the game's give task, the weapon, the ped.
pub(super) static GIVING: Mutex<Option<(Creation, u32, Value)>> = Mutex::new(None);

/// The weapons being taken from this game's player.
pub(super) static TAKING: Mutex<Vec<Taking>> = Mutex::new(Vec::new());

/// When an order that waits was last logged, so a wait shows in the log every few seconds,
/// not every frame.
pub(super) static WAIT_LOGGED: Mutex<Option<std::time::Instant>> = Mutex::new(None);

pub(super) const WAIT_LOG_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

/// The server's order, if it is one for the local player and every value is one the game takes.
pub(super) fn read(order: &romevi_session::Order) -> Option<Order> {
    let number = |value: f64| value.is_finite().then_some(value);
    match order {
        romevi_session::Order::Spawn(spawn) => Some(Order::Spawn {
            position: [number(spawn.x)?, number(spawn.y)?, number(spawn.z)?],
            heading: number(spawn.heading)?,
            token: spawn.token.clone(),
        }),
        romevi_session::Order::Teleport(teleport) => {
            let [x, y, z] = teleport.position.map(f64::from);
            let heading = match teleport.heading {
                Some(heading) => Some(number(f64::from(heading))?),
                None => None,
            };
            Some(Order::Teleport {
                position: [number(x)?, number(y)?, number(z)?],
                heading,
            })
        }
        romevi_session::Order::GiveWeapon(give) => Some(Order::Weapon {
            weapon: Some(give.weapon).filter(|key| *key != 0)?,
        }),
        romevi_session::Order::TakeWeapon(take) => Some(Order::TakeWeapon {
            weapon: Some(take.weapon).filter(|key| *key != 0)?,
        }),
        romevi_session::Order::Armour(armour) => Some(Order::Armour {
            amount: armour.amount.clamp(0, MAX_ARMOUR),
        }),
        _ => None,
    }
}

/// From the session thread: the server's orders of one synchronisation.
pub fn orders(received: &[romevi_session::Order]) {
    for order in received {
        if let romevi_session::Order::SpawnHeld(spawn_held) = order {
            tracing::info!(
                "the server says this player's spawn is {}",
                if spawn_held.held {
                    "held"
                } else {
                    "no longer held"
                }
            );
            HELD.store(spawn_held.held, Ordering::Release);
        }
    }
    let Ok(mut orders) = ORDERS.lock() else {
        return;
    };
    for order in received.iter().filter_map(read) {
        match &order {
            Order::Spawn { .. } => tracing::info!("the server orders a spawn"),
            Order::Teleport { .. } => tracing::info!("the server orders a teleport"),
            Order::Weapon { weapon } => {
                tracing::info!("the server gives this player weapon {weapon:08X}");
                crate::game::disarm::given(*weapon);
            }
            Order::TakeWeapon { weapon } => {
                tracing::info!("the server takes weapon {weapon:08X} from this player");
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

/// For the session thread: the answers that tell the server its spawns were carried out.
pub fn answers() -> Vec<Spawned> {
    DONE.lock()
        .map(|mut done| std::mem::take(&mut *done))
        .unwrap_or_default()
        .into_iter()
        .map(|token| Spawned { token })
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
    if let Ok(mut taking) = TAKING.lock() {
        taking.clear();
    }
    HELD.store(false, Ordering::Release);
    super::arrival::clear();
}
