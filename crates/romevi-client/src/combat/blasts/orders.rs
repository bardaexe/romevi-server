// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's blast orders and the claims this game sends: read from the pushed orders, queued
//! for the frame, and taken by the session thread.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use romevi_game::hooks;
use romevi_session::PlayerId;
use romevi_session::blast::{Explosion, Ignition, Launch};
use romevi_session::packet::ToServer;

use super::local::{BURNING, LOCAL, Local};

/// Orders and claims kept between frames.
const KEPT: usize = 64;
/// The largest scale an ordered explosion may have.
const MAX_SCALE: f32 = 4.0;
/// The nearest and farthest a `fireOut` puts fires out, in metres (the server's
/// `World.StopFiresNear` limits).
const FIRE_OUT_RADII: std::ops::RangeInclusive<f32> = 0.5..=100.0;

/// An order of the server's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Order {
    Explosion {
        kind: u32,
        at: [f32; 3],
        scale: f32,
        owner: Option<PlayerId>,
        weapon: u32,
        /// The server's id of the launch it ends; 0 for none.
        projectile: u64,
    },
    Projectile {
        id: u64,
        owner: PlayerId,
        weapon: u32,
        at: [f32; 3],
        velocity: [f32; 3],
    },
    Fire {
        at: [f32; 3],
        owner: Option<PlayerId>,
        player: Option<PlayerId>,
        /// A shared vehicle (its server id; 0 none).
        vehicle: u64,
        weapon: u32,
    },
    Refused {
        claim: Claim,
        code: u32,
    },
    /// Put out every fire within `radius` of `at`.
    FireOut {
        at: [f32; 3],
        radius: f32,
    },
}

/// What kind of claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Claim {
    Explosion,
    Projectile,
    Fire,
}

/// A claim waiting for the session thread (an explosion without its `seen` yet).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pending {
    Explosion(Explosion),
    Launch(Launch),
    Fire(Ignition),
    /// The local player started (true) or stopped burning.
    Burning(bool),
}

pub(super) static ORDERS: Mutex<VecDeque<Order>> = Mutex::new(VecDeque::new());

static CLAIMS: Mutex<VecDeque<Pending>> = Mutex::new(VecDeque::new());

/// The server of this session was told whether the hooks are on.
static HOOKS_TOLD: AtomicBool = AtomicBool::new(false);

/// `value` when every component is a number.
fn vec3(value: [f32; 3]) -> Option<[f32; 3]> {
    value
        .iter()
        .all(|component| component.is_finite())
        .then_some(value)
}

/// The server's order, if it is about blasts and every value is one the game takes.
pub(crate) fn read(order: &romevi_session::Order) -> Option<Order> {
    use romevi_session::order;
    let id = |id: u64| (id != 0).then(|| PlayerId::new(id));
    match order {
        romevi_session::Order::Explosion(explosion) => Some(Order::Explosion {
            kind: explosion.kind,
            at: vec3(explosion.at)?,
            scale: Some(explosion.scale)
                .filter(|scale| scale.is_finite())
                .unwrap_or(1.0)
                .clamp(0.0, MAX_SCALE),
            owner: id(explosion.owner),
            weapon: explosion.weapon,
            projectile: explosion.projectile,
        }),
        romevi_session::Order::Projectile(projectile) => Some(Order::Projectile {
            id: projectile.id,
            owner: id(projectile.owner)?,
            weapon: projectile.weapon,
            at: vec3(projectile.at)?,
            velocity: vec3(projectile.velocity)?,
        }),
        romevi_session::Order::Fire(fire) => Some(Order::Fire {
            at: vec3(fire.at)?,
            owner: id(fire.owner),
            player: id(fire.player),
            vehicle: fire.vehicle,
            weapon: fire.weapon,
        }),
        romevi_session::Order::FireOut(out) => Some(Order::FireOut {
            at: vec3(out.at)?,
            radius: Some(out.radius)
                .filter(|radius| radius.is_finite())?
                .clamp(*FIRE_OUT_RADII.start(), *FIRE_OUT_RADII.end()),
        }),
        romevi_session::Order::BlastRefused(refused) => Some(Order::Refused {
            claim: match refused.claim {
                order::Claim::Explosion => Claim::Explosion,
                order::Claim::Projectile => Claim::Projectile,
                order::Claim::Fire => Claim::Fire,
            },
            code: refused.code,
        }),
        _ => None,
    }
}

/// From the session thread: the server's orders of one turn.
pub(crate) fn orders(received: &[romevi_session::Order]) {
    let Ok(mut orders) = ORDERS.lock() else {
        return;
    };
    for order in received.iter().filter_map(read) {
        if orders.len() == KEPT {
            orders.pop_front();
        }
        orders.push_back(order);
    }
}

pub(super) fn claim(pending: Pending) {
    if let Ok(mut claims) = CLAIMS.lock() {
        if claims.len() == KEPT {
            claims.pop_front();
        }
        claims.push_back(pending);
    }
}

/// Whether claims wait to be sent.
pub(crate) fn waiting() -> bool {
    CLAIMS.lock().is_ok_and(|claims| !claims.is_empty())
}

/// For the session thread: the claims to send, in order, explosions stamped with `seen` (the
/// server's time of what the game shows now).
pub(crate) fn claims(seen: u32) -> Vec<ToServer> {
    CLAIMS
        .lock()
        .map(|mut claims| claims.drain(..).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .map(|pending| match pending {
            Pending::Explosion(explosion) => ToServer::Explosion(Explosion { seen, ..explosion }),
            Pending::Launch(launch) => ToServer::Projectile(launch),
            Pending::Fire(fire) => ToServer::Fire(fire),
            Pending::Burning(burning) => ToServer::Burning { burning },
        })
        .collect()
}

/// For the session thread: once a session, whether this game's hooks are on (`game.hooks`).
pub(crate) fn hooks_status() -> Option<ToServer> {
    (!HOOKS_TOLD.swap(true, Ordering::AcqRel)).then(|| ToServer::Hooks {
        on: hooks::installed(),
    })
}

/// The session ended: that server's orders, this game's claims to it, and what was kept of
/// both, are void.
pub(crate) fn clear() {
    if let Ok(mut orders) = ORDERS.lock() {
        orders.clear();
    }
    if let Ok(mut claims) = CLAIMS.lock() {
        claims.clear();
    }
    if let Ok(mut local) = LOCAL.lock() {
        *local = Local::new();
    }
    HOOKS_TOLD.store(false, Ordering::Release);
    BURNING.store(false, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_session_hears_again_of_the_hooks_and_of_a_player_on_fire() {
        clear();
        assert!(hooks_status().is_some());
        assert!(hooks_status().is_none(), "once a session");
        BURNING.store(true, Ordering::Release);
        clear();
        assert!(hooks_status().is_some());
        assert!(!BURNING.load(Ordering::Acquire), "burning is news again");
        clear();
    }
}
