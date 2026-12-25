// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Hooks on the game's damage, explosions, fires, projectiles and shots: see what the game is about
//! to do, and per the framework's [`Policy`] let it, stop it or change the amount.
//!
//! | Hook | Where | How | Can |
//! | --- | --- | --- | --- |
//! | damage | `DamageInfo::Compute` entry ([`sites::DAMAGE`]) | entry hook | observe, block, change the amount |
//! | explosion | 21 request calls, 4 direct create calls | call replaced | observe, block, change the damage scale |
//! | fire | 26 calls to the four fire creators | call replaced | observe, block |
//! | projectile | 3 calls to projectile set-up | call-site before-hook | observe |
//! | shot | the 2 calls to what fires a prepared shot | call-site before-hook | observe |
//! | script start | the one call to the start-by-name worker ([`starts::SITE`]) | call replaced | refuse starts once free roam has begun |
//! | weapon drop | the three calls to the question before a ped's weapons fall, and the one that takes a weapon out of a hand ([`weapon_drops`]) | call replaced | keep the weapons |
//! | loading screen | the two calls that take it down ([`loading::NATIVE_SITE`], [`loading::FADE_SITE`]) | call replaced | hold it until the join is done |
//! | population at the source | the two calls of the ped creator, the vehicle creator's "may be made" ([`population`]) | call replaced | count, or refuse the game's own population (an experiment) |
//!
//! Nothing above the last four lines is patched unless the framework calls [`install`] (the client
//! does so only when the `ROMEVI_GAME_HOOKS` switch is on), and an installed hook passes every
//! call through untouched until [`enable`]d. The default [`Policy`] allows everything and records
//! nothing. The script start is free roam's, not the policy's: [`starts::install`] patches it on
//! its own, always. The loading screen is the join's: [`loading::install`] patches it on its
//! own, unless the development switch `ROMEVI_JOIN_HOLD=0` is set. The population's creators are
//! an experiment's: [`population::install`] patches them only when the developer switch
//! `ROMEVI_POPULATION_AT_SOURCE` is set. The weapon drops are the game system's `weapon_drops`:
//! [`weapon_drops::install`] patches them on its own, always.
//!
//! The hooks run on whichever game thread makes the call. They decode with guarded reads, decide
//! under a short lock and never call into the game while holding it. A panic in a hook is caught
//! and the call goes ahead as the game meant.
//!
//! `docs/design/GAME-HOOKS.md` has the addresses, the evidence and what still needs the game to
//! confirm.

pub mod decode;
mod handlers;
mod install;
pub mod loading;
pub mod policy;
pub mod population;
pub mod sites;
pub mod start_limit;
pub mod starts;
mod values;
pub mod weapon_drops;

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

pub use decode::{Damage, Entity, EntityKind, Explosion, Fire, FireTarget, Projectile, Shot};
pub use policy::{Context, DamageDecision, Observe, Policy, Rule, Verdict};
pub use values::{entity_address, entity_value};

use crate::image::{Image, plausible};
use crate::player::LOCAL_PLAYER;
pub use install::install;

/// What a hook saw, for [`drain`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Damage {
        damage: Damage,
        decision: DamageDecision,
    },
    /// `ordered`: made by the framework carrying out a server order ([`ordered`]).
    Explosion {
        explosion: Explosion,
        verdict: Verdict,
        ordered: bool,
    },
    Fire {
        fire: Fire,
        verdict: Verdict,
        ordered: bool,
    },
    Projectile(Projectile),
    Shot(Shot),
}

/// At most this many events wait for [`drain`]; more are counted and dropped.
pub const EVENTS: usize = 1024;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("the game hooks are already installed")]
    Installed,
}

/// What [`install`] patched, and the calls the runtime refused (it refuses unless the bytes there
/// are exactly what was expected, and changes nothing then).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub patched: usize,
    pub refused: Vec<(&'static str, u64)>,
}

static INSTALLED: OnceLock<()> = OnceLock::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);
static POLICY: LazyLock<Mutex<Policy>> = LazyLock::new(|| Mutex::new(Policy::default()));
static QUEUE: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());
static DROPPED: AtomicU64 = AtomicU64::new(0);
static FRAME: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static ORDERED: Cell<u32> = const { Cell::new(0) };
}

/// Whether [`install`] ran.
pub fn installed() -> bool {
    INSTALLED.get().is_some()
}

/// Turn the installed hooks on or off. Off, every call goes through untouched and unseen.
pub fn enable(on: bool) {
    ACTIVE.store(on, Ordering::Release);
}

pub fn enabled() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

/// Change the policy. Do not call into the game from `change`: a hook on this thread would wait
/// for the lock.
pub fn with_policy<R>(change: impl FnOnce(&mut Policy) -> R) -> R {
    change(&mut policy())
}

/// Run `order` (the framework carrying out a server order, such as damage or a death) with every
/// damage, explosion and fire it causes on this thread allowed. Orders the game queues for later
/// need a [`Policy::pass`] instead.
pub fn ordered<R>(order: impl FnOnce() -> R) -> R {
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            ORDERED.with(|o| o.set(o.get().saturating_sub(1)));
        }
    }
    ORDERED.with(|o| o.set(o.get().saturating_add(1)));
    let _leave = Leave;
    order()
}

/// Count a frame (once per frame, from the frame tick) and drop the passes that ran out.
pub fn next_frame() -> u64 {
    let frame = FRAME.fetch_add(1, Ordering::AcqRel) + 1;
    policy().expire(frame);
    frame
}

/// The frame count [`next_frame`] keeps.
pub fn frame() -> u64 {
    FRAME.load(Ordering::Acquire)
}

/// The events recorded since the last call, oldest first, and how many were dropped because the
/// queue was full.
pub fn drain() -> (Vec<Event>, u64) {
    let events = queue().drain(..).collect();
    (events, DROPPED.swap(0, Ordering::AcqRel))
}

fn policy() -> MutexGuard<'static, Policy> {
    POLICY.lock().unwrap_or_else(|e| e.into_inner())
}

fn queue() -> MutexGuard<'static, VecDeque<Event>> {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner())
}

fn record(event: Event) {
    let mut queue = queue();
    if queue.len() >= EVENTS {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    } else {
        queue.push_back(event);
    }
}

fn context(image: &Image) -> Context {
    let local_player = image
        .read_u64(image.at(LOCAL_PLAYER))
        .filter(|&p| plausible(p))
        .unwrap_or(0);
    Context {
        local_player,
        ordered: ORDERED.with(|o| o.get() > 0),
        frame: FRAME.load(Ordering::Acquire),
    }
}

/// The image, while the hooks are on.
fn active() -> Option<&'static Image> {
    if ACTIVE.load(Ordering::Acquire) {
        Image::get()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::handlers::go_ahead;
    use super::*;

    #[test]
    fn ordered_nests_and_unwinds() {
        let depth = || ORDERED.with(|o| o.get());
        assert_eq!(depth(), 0);
        ordered(|| {
            assert_eq!(depth(), 1);
            ordered(|| assert_eq!(depth(), 2));
            assert_eq!(depth(), 1);
        });
        assert_eq!(depth(), 0);
        let _ = std::panic::catch_unwind(|| ordered(|| panic!("an order failed")));
        assert_eq!(depth(), 0, "a panicking order leaves the scope");
    }

    #[test]
    fn the_queue_is_bounded() {
        let shot = Event::Shot(Shot {
            weapon: 1,
            shooter: 2,
            muzzle: None,
            end: None,
        });
        drain();
        for _ in 0..EVENTS + 5 {
            record(shot);
        }
        let (events, dropped) = drain();
        assert_eq!((events.len(), dropped), (EVENTS, 5));
        assert_eq!(drain(), (Vec::new(), 0));
    }

    #[test]
    fn off_hooks_let_every_call_through() {
        enable(false);
        assert!(go_ahead(|| false));
        enable(true);
        assert!(!go_ahead(|| false));
        assert!(go_ahead(|| panic!("a decision failed")), "a panic allows");
        enable(false);
    }
}
