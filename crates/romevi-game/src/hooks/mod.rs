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
//! | shot | 18 calls to `CWeapon::Fire` | call-site before-hook | observe |
//! | script start | the one call to the start-by-name worker ([`starts::SITE`]) | call replaced | refuse starts once free roam has begun |
//!
//! Nothing above the last line is patched unless the framework calls [`install`] (the client does
//! so only when the `ROMEVI_GAME_HOOKS` switch is on), and an installed hook passes every call
//! through untouched until [`enable`]d. The default [`Policy`] allows everything and records
//! nothing. The script start is free roam's, not the policy's: [`starts::install`] patches it on
//! its own, always.
//!
//! The hooks run on whichever game thread makes the call. They decode with guarded reads, decide
//! under a short lock and never call into the game while holding it. A panic in a hook is caught
//! and the call goes ahead as the game meant.
//!
//! `docs/design/GAME-HOOKS.md` has the addresses, the evidence and what still needs the game to
//! confirm.

pub mod decode;
pub mod policy;
pub mod sites;
pub mod starts;

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

use romevi_abi::Regs;

pub use decode::{Damage, Entity, EntityKind, Explosion, Fire, FireTarget, Projectile, Shot};
pub use policy::{Context, DamageDecision, Observe, Policy, Rule, Verdict};

use crate::image::{Image, plausible};
use crate::player::LOCAL_PLAYER;
use sites::{FIRES, Target, field};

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

/// Patch the game. Only possible while the runtime is attaching the framework; once per process.
pub fn install(image: &Image) -> Result<Report, Error> {
    INSTALLED.set(()).map_err(|_| Error::Installed)?;
    let host = image.host();
    let mut report = Report::default();
    let mut tally = |name: &'static str, site: u64, code: i32| {
        if code == 0 {
            report.patched += 1;
        } else {
            report.refused.push((name, site));
        }
    };

    // SAFETY: the runtime checks the prologue bytes before patching; `damage` only reads the
    // registers it is given and writes the two fields documented in `sites::field`.
    let code = unsafe {
        (host.hook)(
            image.at(sites::DAMAGE),
            sites::DAMAGE_PROLOGUE.as_ptr(),
            sites::DAMAGE_PROLOGUE.len(),
            damage,
        )
    };
    tally("damage", sites::DAMAGE, code);

    let replaced: [(Target, u64); 6] = [
        (
            sites::EXPLOSION_REQUEST,
            explosion_request as *const () as u64,
        ),
        (
            sites::EXPLOSION_CREATE,
            explosion_create as *const () as u64,
        ),
        (FIRES[0], fire::<0> as *const () as u64),
        (FIRES[1], fire::<1> as *const () as u64),
        (FIRES[2], fire::<2> as *const () as u64),
        (FIRES[3], fire::<3> as *const () as u64),
    ];
    for (target, replacement) in replaced {
        for &site in target.sites {
            // SAFETY: the runtime checks the call at `site` goes to the target; each replacement
            // has the target's arguments and result and calls it unless the policy blocks.
            let code =
                unsafe { (host.replace)(image.at(site), image.at(target.offset), replacement) };
            tally(target.name, site, code);
        }
    }

    let observed: [(Target, romevi_abi::Before); 2] =
        [(sites::PROJECTILE, projectile), (sites::SHOT, shot)];
    for (target, before) in observed {
        for &site in target.sites {
            // SAFETY: as above; the before-hooks only read.
            let code = unsafe { (host.redirect)(image.at(site), image.at(target.offset), before) };
            tally(target.name, site, code);
        }
    }
    Ok(report)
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

// --- damage ---------------------------------------------------------------------------------

/// Entry of `DamageInfo::Compute(info: rcx, response: rdx)`.
unsafe extern "C" fn damage(regs: *mut Regs) {
    let Some(image) = active() else { return };
    // SAFETY: the thunk's saved registers, valid for this call.
    let (info, response) = unsafe { ((*regs).rcx, (*regs).rdx) };
    let _ = std::panic::catch_unwind(|| on_damage(image, info, response));
}

fn on_damage(image: &Image, info: u64, response: u64) {
    let places = (image.at(sites::POOLS), image.at(sites::PHYSICS_LEVEL));
    let Some(damage) = Damage::read(image, places, info, response) else {
        return;
    };
    let cx = context(image);
    let (decision, observe) = {
        let mut policy = policy();
        (policy.decide_damage(&damage, &cx), policy.observe.damage)
    };
    match decision.verdict {
        Verdict::Allow => {}
        Verdict::Block => {
            // Bit 0 of the response's flags on entry: `Compute` marks the damage cancelled and
            // returns false, the game's own path for a damage that must not happen.
            let flags = response + field::response::FLAGS;
            if let Some([byte]) = image.read::<1>(flags) {
                // SAFETY: the game's response, just read, which `Compute` is about to use.
                unsafe { std::ptr::write_volatile(flags as *mut u8, byte | 1) };
            }
        }
        Verdict::Amount(amount) => {
            // SAFETY: the amount `Damage::read` just read, in the info `Compute` is about to use.
            unsafe {
                std::ptr::write_unaligned((info + field::damage::AMOUNT) as *mut f32, amount)
            };
        }
    }
    if observe {
        record(Event::Damage { damage, decision });
    }
}

// --- explosions -----------------------------------------------------------------------------

type Request = unsafe extern "C" fn(u64, u64, u64) -> u64;

/// Replaces `AddExplosion(args, u8, u32)` at its call sites. Its result is unused there.
extern "C" fn explosion_request(args: u64, b: u64, c: u64) -> u64 {
    let Some(image) = Image::get() else { return 0 };
    if !go_ahead(|| on_explosion(image, args, 0)) {
        return 0;
    }
    // SAFETY: the function the game was calling, with the caller's own arguments.
    unsafe { original::<Request>(image, sites::EXPLOSION_REQUEST.offset)(args, b, c) }
}

/// Replaces `CreateExplosion(args, projectile, force) -> bool` at its direct call sites. Blocked,
/// it answers false, as when the game could not make the explosion.
extern "C" fn explosion_create(args: u64, projectile: u64, force: u64) -> u64 {
    let Some(image) = Image::get() else { return 0 };
    if !go_ahead(|| on_explosion(image, args, projectile)) {
        return 0;
    }
    // SAFETY: as above.
    unsafe { original::<Request>(image, sites::EXPLOSION_CREATE.offset)(args, projectile, force) }
}

fn on_explosion(image: &Image, args: u64, projectile: u64) -> bool {
    let Some(explosion) = Explosion::read(image, args, projectile) else {
        return true;
    };
    let cx = context(image);
    let near = near_local_player(image, Some(explosion.position), 0, BLAST_NEAR);
    let (verdict, observe) = {
        let mut policy = policy();
        let verdict = policy.decide_explosion(&explosion, &cx);
        if verdict != Verdict::Block && near {
            policy.blast_near(cx.frame + BLAST_FRAMES);
        }
        (verdict, policy.observe.explosion)
    };
    if let Verdict::Amount(scale) = verdict {
        // SAFETY: the args just read, which the game is about to use.
        unsafe {
            std::ptr::write_unaligned((args + field::explosion::DAMAGE_SCALE) as *mut f32, scale)
        };
    }
    if observe {
        record(Event::Explosion {
            explosion,
            verdict,
            ordered: cx.ordered,
        });
    }
    verdict != Verdict::Block
}

// --- fires ----------------------------------------------------------------------------------

type Creator = unsafe extern "C" fn(u64) -> u64;

/// Replaces fire creator `FIRES[T]` at its call sites. Blocked, it answers 0: no fire was made.
extern "C" fn fire<const T: usize>(params: u64) -> u64 {
    let Some(image) = Image::get() else { return 0 };
    let target = [
        FireTarget::World,
        FireTarget::Ped,
        FireTarget::Vehicle,
        FireTarget::Object,
    ][T];
    if !go_ahead(|| on_fire(image, target, params)) {
        return 0;
    }
    // SAFETY: as above.
    unsafe { original::<Creator>(image, FIRES[T].offset)(params) }
}

fn on_fire(image: &Image, target: FireTarget, params: u64) -> bool {
    let Some(fire) = Fire::read(image, target, params) else {
        return true;
    };
    let cx = context(image);
    let near = near_local_player(image, fire.position, fire.entity, FIRE_NEAR);
    let (verdict, observe) = {
        let mut policy = policy();
        let verdict = policy.decide_fire(&fire, &cx);
        if verdict != Verdict::Block && near {
            policy.blast_near(cx.frame + BLAST_FRAMES);
        }
        (verdict, policy.observe.fire)
    };
    if observe {
        record(Event::Fire {
            fire,
            verdict,
            ordered: cx.ordered,
        });
    }
    verdict != Verdict::Block
}

// --- projectiles and shots (observed) -------------------------------------------------------

/// Before `ProjectileSetUp(component: rcx, _, weapon: r8d, _, owner: 5th argument, ...)`.
unsafe extern "C" fn projectile(regs: *mut Regs) {
    let Some(image) = active() else { return };
    // SAFETY: the thunk's saved registers; `ret` is the caller's own return-address slot, so the
    // fifth argument is 0x28 bytes above it.
    let (rcx, r8, slot) = unsafe { ((*regs).rcx, (*regs).r8, &raw const (*regs).ret) };
    let _ = std::panic::catch_unwind(|| {
        if !policy().observe.projectile {
            return;
        }
        let Some(owner) = image.read_u64(slot as u64 + 0x28) else {
            return;
        };
        if let Some(p) = Projectile::read(image, rcx, r8, owner) {
            record(Event::Projectile(p));
        }
    });
}

/// Before `CWeapon::Fire(weapon: rcx, params: rdx, ...)`.
unsafe extern "C" fn shot(regs: *mut Regs) {
    let Some(image) = active() else { return };
    // SAFETY: the thunk's saved registers.
    let (weapon, params) = unsafe { ((*regs).rcx, (*regs).rdx) };
    let _ = std::panic::catch_unwind(|| {
        if !policy().observe.shot {
            return;
        }
        if let Some(s) = Shot::read(image, weapon, params) {
            record(Event::Shot(s));
        }
    });
}

// --- entities -------------------------------------------------------------------------------

#[repr(C)]
struct Lookup {
    function: u64,
    value: [u64; 2],
    result: u64,
}

unsafe extern "C" fn lookup(argument: *mut std::ffi::c_void) {
    // SAFETY: `argument` is a `Lookup` on `entity_address`'s stack, its function the game's.
    unsafe {
        let call = &mut *argument.cast::<Lookup>();
        let function: unsafe extern "C" fn(*const u64) -> u64 =
            std::mem::transmute(call.function as usize);
        call.result = function(call.value.as_ptr());
    }
}

/// The address of the entity a script entity value names (the 16 bytes natives take, low half
/// first), through the game's own lookup; `None` when it names nothing. Compare it with what the
/// hooks report, and give it to [`Policy::add_stand_in`].
///
/// # Safety
/// On the game's main thread, from the frame tick (the lookup takes the game's entity lock).
pub unsafe fn entity_address(image: &Image, value: u128) -> Option<u64> {
    let mut call = Lookup {
        function: image.at(sites::ENTITY_FROM_VALUE),
        value: [value as u64, (value >> 64) as u64],
        result: 0,
    };
    // SAFETY: the caller's promise; `call` lives on this frame through the call, and a fault in
    // the game's lookup ends it through the guard.
    unsafe { crate::guard::call(lookup, (&raw mut call).cast()) }.ok()?;
    crate::pools::HEAP
        .contains(&call.result)
        .then_some(call.result)
}

struct ValueOf {
    lock: u64,
    acquire: u64,
    release: u64,
    function: u64,
    entity: u64,
    out: [u64; 2],
}

unsafe extern "C" fn value_of(argument: *mut std::ffi::c_void) {
    // SAFETY: `argument` is a `ValueOf` on `entity_value`'s stack, its functions the game's.
    unsafe {
        let call = &mut *argument.cast::<ValueOf>();
        let lock: unsafe extern "C" fn(u64) = std::mem::transmute(call.acquire as usize);
        let unlock: unsafe extern "C" fn(u64) = std::mem::transmute(call.release as usize);
        let function: unsafe extern "C" fn(u64, *mut u64, u32) =
            std::mem::transmute(call.function as usize);
        lock(call.lock);
        function(call.entity, call.out.as_mut_ptr(), 2);
        unlock(call.lock);
    }
}

/// The script value (the 16 bytes natives take, low half first) of the entity at `address`,
/// made if it has none yet, the way the game's own natives give one (`GET_CLOSEST_VEHICLE`'s
/// worker calls `+0x1FBBAC0(vehicle, out, 2)` at `+0x4AB3878`, `GET_PED_IN_VEHICLE_SEAT`'s
/// `+0x2A6520(ped, out, 2)`), under the game's native lock as they are. `kind` is the entity's
/// (`crate::pools::VEHICLE` or `PED`). Kept only when it names the same entity back
/// ([`entity_address`]).
///
/// # Safety
/// As [`entity_address`]; `address` is a live entity of `kind` (a census found it this frame).
pub unsafe fn entity_value(image: &Image, address: u64, kind: u8) -> Option<u128> {
    let function = match kind {
        crate::pools::VEHICLE => sites::VEHICLE_VALUE,
        crate::pools::PED => sites::PED_VALUE,
        _ => return None,
    };
    let mut call = ValueOf {
        lock: image.at(crate::lock::SCRIPT_LOCK),
        acquire: image.at(crate::lock::ACQUIRE),
        release: image.at(crate::lock::RELEASE),
        function: image.at(function),
        entity: address,
        out: [0; 2],
    };
    let before = crate::lock::state(image);
    // SAFETY: the caller's promise; `call` lives on this frame through the call. A fault ends
    // the call through the guard, and then the game: it faulted holding the native lock.
    if let Err(fault) = unsafe { crate::guard::call(value_of, (&raw mut call).cast()) } {
        crate::natives::fault_checked(image, None, before, fault);
        return None;
    }
    let value = u128::from(call.out[0]) | u128::from(call.out[1]) << 64;
    // SAFETY: the caller's promise.
    (value != 0 && unsafe { entity_address(image, value) } == Some(address)).then_some(value)
}

// --- helpers --------------------------------------------------------------------------------

/// Metres from the local player within which an explosion, and a fire, is near them.
const BLAST_NEAR: f32 = 30.0;
const FIRE_NEAR: f32 = 8.0;
/// Frames after an explosion or fire near the local player in which their damage is its doing.
const BLAST_FRAMES: u64 = 90;

/// Whether `at` (or else `entity`'s place) is within `reach` of the local player, or `entity` is
/// the local player. Only when the policy withholds blast damage: otherwise nothing is read.
fn near_local_player(image: &Image, at: Option<[f32; 3]>, entity: u64, reach: f32) -> bool {
    if !policy().withhold_blasts {
        return false;
    }
    let Some(me) = crate::player::local(image) else {
        return false;
    };
    let local = image.read_u64(image.at(LOCAL_PLAYER)).unwrap_or(0);
    if entity != 0 && entity == local {
        return true;
    }
    let Some(at) = at.or_else(|| crate::player::position_of(image, entity)) else {
        return false;
    };
    let d: f32 = (0..3).map(|i| (at[i] - me.position[i]).powi(2)).sum();
    d.sqrt() <= reach
}

/// Whether a replaced call goes ahead: yes while the hooks are off, and when deciding panics.
fn go_ahead(decide: impl FnOnce() -> bool + std::panic::UnwindSafe) -> bool {
    !enabled() || std::panic::catch_unwind(decide).unwrap_or(true)
}

/// The game function at `offset`, as `F`.
///
/// # Safety
/// `F` is a function pointer type matching that function's arguments and result.
unsafe fn original<F: Copy>(image: &Image, offset: u64) -> F {
    let address = image.at(offset) as usize;
    // SAFETY: `F` is a function pointer (the caller's promise), the size of a usize.
    unsafe { std::mem::transmute_copy::<usize, F>(&address) }
}

#[cfg(test)]
mod tests {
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
