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
    reserve_low_memory();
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
    });
    frame::install(image, tick).map_err(|e| e.to_string())?;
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

/// Hold the free memory below 4 GiB empty for the rest of the game, before the game's threads
/// start: a number a script gives a native is 32 bits, so it can never point at anything
/// mapped after this (`romevi_game::memory`). What was mapped there already is logged; a
/// number that points into it is refused when a native is called.
fn reserve_low_memory() {
    let reservation = romevi_game::memory::reserve_low();
    tracing::info!("low memory: {reservation}");
    const SHOWN: usize = 32;
    for (what, regions) in [
        ("in use", &reservation.in_use),
        ("reserved by another", &reservation.held),
    ] {
        for region in regions.iter().take(SHOWN) {
            tracing::info!(
                "low memory {what}: {:#010x}..{:#010x}",
                region.base,
                region.base + region.size
            );
        }
        if regions.len() > SHOWN {
            tracing::info!("low memory {what}: {} more regions", regions.len() - SHOWN);
        }
    }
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
}

static TICK: Mutex<Option<Tick>> = Mutex::new(None);

/// Once per frame, on the game's main thread.
fn tick() {
    let Some(image) = Image::get() else { return };
    let Ok(mut guard) = TICK.lock() else { return };
    let Some(state) = guard.as_mut() else { return };
    if state.failed {
        return;
    }
    let owner = match state.owner {
        Some(owner) => owner,
        // The game script the owner copies runs once the player is in the world.
        None if player::local(image).is_none() => return,
        // SAFETY: the frame driver runs on the game's main thread.
        None => match unsafe { Owner::start(image, state.verified) } {
            Ok(owner) => {
                tracing::info!("framework script thread {} started", owner.id);
                state.owner = Some(owner);
                owner
            }
            Err(script::Error::NotReady | script::Error::NoHost) => return,
            Err(error) => {
                tracing::error!(
                    "framework script thread refused: {error}; online features stay off"
                );
                state.failed = true;
                return;
            }
        },
    };
    // SAFETY: as above.
    let verified = state.verified;
    if let Err(error) =
        unsafe { owner.tick(image, || crate::features::tick(image, verified, owner.id)) }
    {
        tracing::error!("framework tick stopped: {error}");
        state.failed = true;
    }
}
