// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! DUIs on game models' own screens (`dui:SetOnModelScreen`), as the framework's parts share
//! them: the claims (`crate::pages::dui` writes them as in-game functions say), the game's live
//! script render targets and which DUI each is for (`crate::world::model_screens` writes them
//! each frame), which of those the drawing shows (`crate::pages::compose` writes it), and the
//! screens the in-game functions see (`crate::ingame::mailbox` hands them over).
//!
//! The device's view hook reads the targets on the drawing thread: [`any_target`] answers
//! without the lock, and the lock is only ever held to copy.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use romevi_session::packet::ModelScreens;

/// A DUI claimed for models: at the entity's target `index`, any when none; its resource;
/// whether the screen being up means the player uses the thing (`used`), and the game's actions
/// that are the page's while they do (`hold`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Claim {
    pub(crate) dui: u32,
    pub(crate) models: Vec<u64>,
    pub(crate) index: Option<u32>,
    pub(crate) resource: String,
    pub(crate) used: bool,
    pub(crate) hold: Vec<u32>,
}

/// One of the game's live script render targets, as the drawing matches its textures: its id,
/// its size, the DUI shown on it (none: the game's own picture), and whether its textures are
/// worth keeping (it waits for a put, or a DUI is for it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) id: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) swap: Option<u32>,
    pub(crate) follow: bool,
}

#[derive(Default)]
struct Shared {
    claims: Vec<Claim>,
    targets: Vec<Target>,
    shown: BTreeSet<i32>,
    screens: ModelScreens,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
/// Whether the game's render-target natives are followed (`romevi_game::render_targets`).
static SUPPORTED: AtomicBool = AtomicBool::new(false);
/// Whether any DUI is claimed for a model: each present's quick answer.
static ANY_CLAIM: AtomicBool = AtomicBool::new(false);
/// Whether any target is live: the view hook's quick answer.
static ANY_TARGET: AtomicBool = AtomicBool::new(false);
/// Whether the input is not the game's now: the game is not in front, its menu is open, or a
/// page has the keyboard (the input poll's word).
static INPUT_BLOCKED: AtomicBool = AtomicBool::new(false);

fn with<T>(f: impl FnOnce(&mut Shared) -> T) -> T {
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    f(shared.get_or_insert_with(Shared::default))
}

/// Whether this game can follow its models' screens; said once, at attach.
pub(crate) fn set_supported(on: bool) {
    SUPPORTED.store(on, Ordering::Release);
}

/// Whether DUIs can be shown on its models' screens: it follows them, and the framework draws (not
/// in a safe start).
pub(crate) fn supported() -> bool {
    SUPPORTED.load(Ordering::Acquire) && super::settings::drawing_layer()
}

/// The claims, as the in-game functions left them.
pub(crate) fn set_claims(claims: Vec<Claim>) {
    ANY_CLAIM.store(!claims.is_empty(), Ordering::Release);
    with(|shared| shared.claims = claims);
}

/// Whether any DUI is claimed for a model, without the lock.
pub(crate) fn any_claim() -> bool {
    ANY_CLAIM.load(Ordering::Acquire)
}

pub(crate) fn claims() -> Vec<Claim> {
    with(|shared| shared.claims.clone())
}

/// The live targets of this frame.
pub(crate) fn set_targets(targets: Vec<Target>) {
    ANY_TARGET.store(!targets.is_empty(), Ordering::Release);
    with(|shared| shared.targets = targets);
}

pub(crate) fn targets() -> Vec<Target> {
    with(|shared| shared.targets.clone())
}

/// Whether any target is live, without the lock.
pub(crate) fn any_target() -> bool {
    ANY_TARGET.load(Ordering::Acquire)
}

/// The targets whose textures show a DUI now, as the drawing made them.
pub(crate) fn set_shown(shown: BTreeSet<i32>) {
    with(|shared| shared.shown = shown);
}

/// Target `id`'s texture shows its DUI from now (a view made in the device's hook).
pub(crate) fn mark_shown(id: i32) {
    with(|shared| shared.shown.insert(id));
}

pub(crate) fn shown() -> BTreeSet<i32> {
    with(|shared| shared.shown.clone())
}

/// The screens in-game functions see this frame.
pub(crate) fn set_screens(screens: ModelScreens) {
    with(|shared| shared.screens = screens);
}

pub(crate) fn screens() -> ModelScreens {
    with(|shared| ModelScreens {
        supported: supported(),
        up: shared.screens.up.clone(),
    })
}

/// The input poll's word: whether the input is not the game's now.
pub(crate) fn set_input_blocked(blocked: bool) {
    INPUT_BLOCKED.store(blocked, Ordering::Release);
}

pub(crate) fn input_blocked() -> bool {
    INPUT_BLOCKED.load(Ordering::Acquire)
}

/// Whether anything of a server's is held: a claim.
pub(crate) fn holds() -> bool {
    with(|shared| !shared.claims.is_empty())
}

/// Everything forgotten (a switch to another server): no claim, no target followed.
pub(crate) fn clear() {
    ANY_TARGET.store(false, Ordering::Release);
    ANY_CLAIM.store(false, Ordering::Release);
    with(|shared| *shared = Shared::default());
}
