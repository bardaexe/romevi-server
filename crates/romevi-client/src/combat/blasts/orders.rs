// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's blast orders and the claims this game sends: read from the pushed events, queued
//! for the frame, and taken by the session thread.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use romevi_game::hooks;
use romevi_session::PlayerId;
use romevi_session::blast::{Explosion, Ignition, Launch};
use romevi_session::packet::ToServer;
use romevi_session::resource::Event as Pushed;
use serde_json::Value;

use super::local::{BURNING, LOCAL, Local};

pub(super) const EXPLOSION: &str = "romevi:explosion";

pub(super) const PROJECTILE: &str = "romevi:projectile";

pub(super) const FIRE: &str = "romevi:fire";

pub(super) const REFUSED: &str = "romevi:blastRefused";

/// Orders and claims kept between frames.
const KEPT: usize = 64;
/// The largest scale an ordered explosion may have.
const MAX_SCALE: f32 = 4.0;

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

fn vec3(value: &Value) -> Option<[f32; 3]> {
    let array = value.as_array()?;
    if array.len() != 3 {
        return None;
    }
    let mut out = [0.0; 3];
    for (slot, item) in out.iter_mut().zip(array) {
        let component = item.as_f64()? as f32;
        if !component.is_finite() {
            return None;
        }
        *slot = component;
    }
    Some(out)
}

pub(crate) fn read(event: &Pushed) -> Option<Order> {
    let body = event.args.first()?;
    let id = |name: &str| {
        body.get(name)?
            .as_u64()
            .filter(|id| *id != 0)
            .map(PlayerId::new)
    };
    let whole = |name: &str| body.get(name).and_then(Value::as_u64).unwrap_or(0);
    let key = |name: &str| whole(name) as u32;
    match event.name.as_str() {
        EXPLOSION => Some(Order::Explosion {
            kind: key("kind"),
            at: vec3(body.get("at")?)?,
            scale: body
                .get("scale")
                .and_then(Value::as_f64)
                .map(|s| s as f32)
                .filter(|s| s.is_finite())
                .unwrap_or(1.0)
                .clamp(0.0, MAX_SCALE),
            owner: id("owner"),
            weapon: key("weapon"),
            projectile: whole("projectile"),
        }),
        PROJECTILE => Some(Order::Projectile {
            id: body.get("id")?.as_u64()?,
            owner: id("owner")?,
            weapon: key("weapon"),
            at: vec3(body.get("at")?)?,
            velocity: vec3(body.get("velocity")?)?,
        }),
        FIRE => Some(Order::Fire {
            at: vec3(body.get("at")?)?,
            owner: id("owner"),
            player: id("player"),
            vehicle: whole("vehicle"),
            weapon: key("weapon"),
        }),
        REFUSED => Some(Order::Refused {
            claim: match body.get("claim")?.as_str()? {
                "explosion" => Claim::Explosion,
                "projectile" => Claim::Projectile,
                "fire" => Claim::Fire,
                _ => return None,
            },
            code: key("code"),
        }),
        _ => None,
    }
}

/// From the session thread: the server's events of one turn.
pub(crate) fn orders(events: &[Pushed]) {
    let Ok(mut orders) = ORDERS.lock() else {
        return;
    };
    for order in events.iter().filter_map(read) {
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
