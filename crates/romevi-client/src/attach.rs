// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The DLL's entry points, called by the game runtime before the game starts.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use romevi_abi::HostV1;
use romevi_game::image::Image;
use romevi_game::natives::Verified;
use romevi_game::script::{self, Owner};
use romevi_game::{frame, player};

use crate::{settings, storage};

static ATTACHED: AtomicBool = AtomicBool::new(false);

/// Results the runtime understands.
const OK: i32 = 0;
const REFUSED: i32 = -1;

/// The runtime tells the framework which save scope the game uses. 0 accepts it.
///
/// # Safety
/// `world` points to `length` readable bytes, or is null with `length` 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_storage_context_v1(
    online: u32,
    world: *const u8,
    length: usize,
) -> i32 {
    if length > 32 || (world.is_null() && length != 0) {
        return REFUSED;
    }
    let world = if length == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(world, length) }
    };
    match storage::parse(online, world) {
        Some(scope) if storage::accept(&scope) => OK,
        _ => REFUSED,
    }
}

/// The runtime's input poll: the pages (NUI) of the server's resources get the mouse and
/// keyboard while one has the focus, and the answer says so (`crate::nui`).
///
/// # Safety
/// `input` is valid for the call, and its keys for their count.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_input_v1(input: *const crate::nui::Input) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: the caller's contract, passed on.
        let taken = unsafe { crate::nui::input(input) };
        // SAFETY: as above.
        unsafe { crate::nui::keys_for_functions(input, taken) };
        taken
    })
    .unwrap_or(0)
}

/// A frame is about to be presented: the pages are drawn over it (`crate::compose`).
///
/// # Safety
/// `present` is valid for the call, as `crate::compose::Present` says.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_present_v1(present: *const crate::compose::Present) {
    let _ = std::panic::catch_unwind(|| unsafe { crate::compose::present(present) });
}

/// The runtime hands over its table: check the game, fill in the environment, install the frame
/// driver. Hooks can only be installed during this call.
///
/// # Safety
/// `host` points to a valid [`HostV1`] for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_attach_host_v1(host: *const HostV1) -> i32 {
    if host.is_null() || ATTACHED.swap(true, Ordering::SeqCst) {
        return REFUSED;
    }
    let host = unsafe { *host };
    match std::panic::catch_unwind(|| attach(&host)) {
        Ok(Ok(())) => OK,
        Ok(Err(error)) => {
            tracing::error!("ROME VI could not attach: {error}");
            REFUSED
        }
        Err(_) => REFUSED,
    }
}

fn attach(host: &HostV1) -> Result<(), String> {
    let home = settings::home();
    if let Some(home) = &home {
        crate::log::init(home);
    }
    let image = Image::attach(host).map_err(|e| e.to_string())?;

    let voice = match home.as_deref().map(settings::voice_settings) {
        Some(Ok(voice)) => voice,
        Some(Err(error)) => {
            tracing::warn!("ignoring local voice settings: {error}");
            Default::default()
        }
        None => Default::default(),
    };
    let values = settings::resolve(
        |name| std::env::var(name).ok(),
        &voice,
        dll_dir().as_deref(),
    );
    for (name, value) in &values {
        // SAFETY: the runtime attaches the framework before any game thread starts, and this DLL
        // has started none: nothing else reads or writes the environment now.
        unsafe { std::env::set_var(name, value) };
    }

    let verified = Verified::check(image);
    let missing = verified.missing();
    if !missing.is_empty() {
        tracing::warn!(
            "script natives missing in this game: {missing:?}; the features that use them stay off"
        );
    }
    *TICK.lock().map_err(|_| "tick state poisoned")? = Some(Tick {
        verified,
        owner: None,
        failed: false,
        waited: None,
        frames: 0,
    });
    frame::install(image, tick).map_err(|e| e.to_string())?;
    // A native that faults may hold the game's native lock: the game ends, naming it.
    romevi_game::natives::on_fault(crate::natives::native_fault);
    // The game's own bug a resource's `GET_CLOSEST_VEHICLE` would reach is repaired, hooks or not.
    match romevi_game::repair::install(image) {
        0 => tracing::info!("GET_CLOSEST_VEHICLE is repaired for vehicles without seats"),
        code => tracing::warn!(
            "GET_CLOSEST_VEHICLE could not be repaired (the runtime answered {code}): it can end the game near a vehicle without seats"
        ),
    }
    // The development probe (never on for players): settled before the start hook is in place.
    let probe =
        romevi_game::probe::configure(std::env::var(romevi_game::probe::ENV).ok().as_deref());
    if probe.on() {
        tracing::warn!(
            "world probe on ({}): starts logged {}, saves counted {}, scripts allowed in free roam: {}",
            romevi_game::probe::ENV,
            probe.starts,
            probe.saves,
            if probe.allowed.is_empty() {
                "none".to_owned()
            } else {
                probe
                    .allowed
                    .iter()
                    .map(|h| format!("{h:08X}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        );
    }
    if !probe.ignored.is_empty() {
        tracing::warn!(
            "world probe: ignored {:?} in {}",
            probe.ignored,
            romevi_game::probe::ENV
        );
    }
    if let Some(codes) = romevi_game::probe::install(image) {
        for (native, code) in codes {
            match code {
                0 => tracing::info!("world probe: {native} requests are counted"),
                code => tracing::warn!(
                    "world probe: {native} cannot be counted on this build (the runtime answered {code})"
                ),
            }
        }
    }
    // Free roam refuses the game's later script starts, hooks or not.
    match romevi_game::hooks::starts::install(image) {
        0 => tracing::info!(
            "free roam: the game's script starts are watched (only the story script starts once free roam begins)"
        ),
        code => tracing::warn!(
            "free roam: script starts are not refused on this build (the runtime answered {code}); a script that starts in free roam is asked to leave instead"
        ),
    }
    // The key prompts show the player's own keys, unless the switch is off.
    crate::prompts::install(image);
    // The game hooks only when the switch says so; without them the game runs unpatched.
    if std::env::var(settings::GAME_HOOKS).as_deref() == Ok("1") {
        crate::hits::install(image);
    }
    tracing::info!(
        "ROME VI attached: game {:#x} ({} bytes)",
        image.base,
        image.size
    );
    Ok(())
}

/// The folder this DLL was loaded from.
fn dll_dir() -> Option<PathBuf> {
    std::env::var_os("ROMEVI_CLIENT_DLL")
        .map(PathBuf::from)
        .and_then(|p| p.parent().map(PathBuf::from))
}

struct Tick {
    verified: Verified,
    owner: Option<Owner>,
    /// The owner could not be started for a reason that will not change this session.
    failed: bool,
    /// When the wait for the owner was last logged, and how many frames it has lasted.
    waited: Option<std::time::Instant>,
    frames: u64,
}

/// How often a wait for the framework's script thread is logged.
const WAITING_EVERY: std::time::Duration = std::time::Duration::from_secs(15);

impl Tick {
    /// The framework's script thread cannot start yet: say what it waits for, now and then,
    /// with the game scripts that are running, so a wait that never ends shows in the log.
    fn waiting(&mut self, image: &Image, what: &str) {
        self.frames += 1;
        let now = std::time::Instant::now();
        if self.waited.is_some_and(|at| now - at < WAITING_EVERY) {
            return;
        }
        self.waited = Some(now);
        let running: Vec<String> = script::threads(image)
            .iter()
            .map(|t| format!("{:#010x}/{}", t.hash, t.state))
            .collect();
        tracing::info!(
            "framework script thread: waiting for {what} ({} frames so far); game scripts \
             running (hash/state), {}: {}; looking for {:#010x} in state 2",
            self.frames,
            running.len(),
            running.join(" "),
            script::HOST_SCRIPT_HASH,
        );
        if running.is_empty() {
            tracing::info!(
                "framework script thread: the game's thread list as read: {}",
                script::list_report(image)
            );
        }
    }
}

static TICK: Mutex<Option<Tick>> = Mutex::new(None);

/// Once per frame, after the game's script scheduler: on whichever of the game's worker threads
/// ran it this frame. `TICK`'s lock keeps two ticks from ever overlapping.
fn tick() {
    let Some(image) = Image::get() else { return };
    // The key prompts' situation: the game's menus and map.
    crate::prompts::ui(image.native_ui());
    let Ok(mut guard) = TICK.lock() else { return };
    let Some(state) = guard.as_mut() else { return };
    if state.failed {
        return;
    }
    let owner = match state.owner {
        Some(owner) => owner,
        // The game script the owner copies runs once the player is in the world.
        None if player::local(image).is_none() => {
            state.waiting(image, "the local player");
            return;
        }
        // SAFETY: the frame driver runs after the game's script scheduler, where the game's
        // own scripts run.
        None => match unsafe { Owner::start(image, state.verified) } {
            Ok(owner) => {
                tracing::info!("framework script thread {} started", owner.id);
                state.owner = Some(owner);
                owner
            }
            Err(script::Error::NotReady) => {
                state.waiting(image, "the game to report it is ready");
                return;
            }
            Err(script::Error::NoHost) => {
                state.waiting(image, "the game script the framework copies");
                return;
            }
            Err(error) => {
                tracing::error!(
                    "framework script thread refused: {error}; online features stay off"
                );
                state.failed = true;
                return;
            }
        },
    };
    // The story's holds on place categories, released in their holders' own scopes: entered
    // from here, outside the framework's.
    // SAFETY: as above; the owner has started.
    unsafe { crate::places::holds(image) };
    // SAFETY: as above.
    let verified = state.verified;
    if let Err(error) = unsafe {
        owner.tick(image, || {
            // Before the first native: whether the lock reads true on this build.
            crate::natives::check_lock(image);
            crate::features::tick(image, verified, owner.id)
        })
    } {
        tracing::error!("framework tick stopped: {error}");
        state.failed = true;
    }
}
