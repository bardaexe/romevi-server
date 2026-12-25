// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The hooks themselves: the game's damage, explosions and fires decided by the policy, its
//! projectiles and shots observed.

use romevi_abi::Regs;

use super::*;
use sites::{FIRES, field};

// --- damage ---------------------------------------------------------------------------------

/// Entry of `DamageInfo::Compute(info: rcx, response: rdx)`.
pub(super) unsafe extern "C" fn damage(regs: *mut Regs) {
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
    let now = context(image);
    let (decision, observe) = {
        let mut policy = policy();
        (policy.decide_damage(&damage, &now), policy.observe.damage)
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
pub(super) extern "C" fn explosion_request(args: u64, b: u64, c: u64) -> u64 {
    let Some(image) = Image::get() else { return 0 };
    if !go_ahead(|| on_explosion(image, args, 0)) {
        return 0;
    }
    // SAFETY: the function the game was calling, with the caller's own arguments.
    unsafe { original::<Request>(image, sites::EXPLOSION_REQUEST.offset)(args, b, c) }
}

/// Replaces `CreateExplosion(args, projectile, force) -> bool` at its direct call sites. Blocked,
/// it answers false, as when the game could not make the explosion.
pub(super) extern "C" fn explosion_create(args: u64, projectile: u64, force: u64) -> u64 {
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
    let now = context(image);
    let near = near_local_player(image, Some(explosion.position), 0, BLAST_NEAR);
    let (verdict, observe) = {
        let mut policy = policy();
        let verdict = policy.decide_explosion(&explosion, &now);
        if verdict != Verdict::Block && near {
            policy.blast_near(now.frame + BLAST_FRAMES);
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
            ordered: now.ordered,
        });
    }
    verdict != Verdict::Block
}

// --- fires ----------------------------------------------------------------------------------

type Creator = unsafe extern "C" fn(u64) -> u64;

/// Replaces fire creator `FIRES[T]` at its call sites. Blocked, it answers 0: no fire was made.
pub(super) extern "C" fn fire<const T: usize>(params: u64) -> u64 {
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
    let now = context(image);
    let near = near_local_player(image, fire.position, fire.entity, FIRE_NEAR);
    let (verdict, observe) = {
        let mut policy = policy();
        let verdict = policy.decide_fire(&fire, &now);
        if verdict != Verdict::Block && near {
            policy.blast_near(now.frame + BLAST_FRAMES);
        }
        (verdict, policy.observe.fire)
    };
    if observe {
        record(Event::Fire {
            fire,
            verdict,
            ordered: now.ordered,
        });
    }
    verdict != Verdict::Block
}

// --- projectiles and shots (observed) -------------------------------------------------------

/// Before `ProjectileSetUp(component: rcx, _, weapon: r8d, _, owner: 5th argument, ...)`.
pub(super) unsafe extern "C" fn projectile(regs: *mut Regs) {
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

/// Before a weapon fires (`sites::SHOT`): `(weapon: rcx, prepared: rdx, ...)`.
pub(super) unsafe extern "C" fn shot(regs: *mut Regs) {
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
    let distance_squared: f32 = (0..3).map(|i| (at[i] - me.position[i]).powi(2)).sum();
    distance_squared.sqrt() <= reach
}

/// Whether a replaced call goes ahead: yes while the hooks are off, and when deciding panics.
pub(super) fn go_ahead(decide: impl FnOnce() -> bool + std::panic::UnwindSafe) -> bool {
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
