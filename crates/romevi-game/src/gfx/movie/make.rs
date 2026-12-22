// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Loading a movie of ours and making its instance, as the game's store and instance making do.

use super::super::{Engine, guarded};
use super::{
    ACTION_CONTROL, Definition, Failure, HEAP_SETTINGS_BYTES, Movie, Viewport, address_text,
    layout, memory_params,
};

fn manager(engine: &Engine) -> Result<u64, Failure> {
    match engine.image.read_u64(engine.at(super::super::MANAGER)) {
        Some(manager) if manager != 0 => Ok(manager),
        _ => Err(Failure::NoManager),
    }
}

fn word(engine: &Engine, address: u64) -> u64 {
    engine.image.read_u64(address).unwrap_or(0)
}

/// Load `bytes` (which must stay alive while the definition lives) with the store's loader.
///
/// # Safety
/// The game's world is up (the store has its loader); any thread the loader may run on: the
/// store's own loads run on its streaming thread.
pub unsafe fn load(engine: &Engine, bytes: &[u8], tag: &str) -> Result<Definition, Failure> {
    let holder = word(
        engine,
        engine.at(super::super::STORE + layout::STORE_LOADER),
    );
    let loader = word(engine, holder + layout::HOLDER_LOADER);
    if holder == 0 || loader == 0 {
        return Err(Failure::NoLoader);
    }
    let flags = engine
        .image
        .read_u32(holder + layout::HOLDER_FLAGS)
        .unwrap_or(0);
    let path = address_text(bytes, tag).ok_or(Failure::BadPath)?;
    let function = engine.at(super::super::LOAD.rva);
    let mut definition = 0u64;
    // SAFETY: the loader function was checked; its loader and flags are the store's own, the
    // path is a C string alive through the call, naming bytes alive through it.
    unsafe {
        guarded(&mut || {
            let load: unsafe extern "C" fn(u64, u32, *const i8) -> u64 =
                std::mem::transmute(function as usize);
            definition = load(loader, flags, path.as_ptr());
        })
    }?;
    match definition {
        0 => Err(Failure::NotLoaded),
        address => Ok(Definition(address)),
    }
}

/// Make an instance of `definition` in `viewport`, as the game makes one, and advance it once.
/// The instance is held by the calling thread until [`Movie::let_go`].
///
/// # Safety
/// On the thread that will advance it (the framework's frame); `definition` is live.
pub unsafe fn instance(
    engine: &Engine,
    definition: &Definition,
    viewport: &Viewport,
) -> Result<Movie, Failure> {
    let manager = manager(engine)?;
    let settings_at = word(engine, manager + layout::MANAGER_HEAP_SETTINGS);
    let mut settings = [0u8; HEAP_SETTINGS_BYTES];
    if settings_at == 0 || !engine.image.read_into(settings_at, &mut settings) {
        return Err(Failure::NoManager);
    }
    let params = memory_params(&settings);
    let holder = word(engine, manager + layout::MANAGER_LOADER);
    let queue = word(engine, manager + layout::MANAGER_QUEUE);
    if holder == 0 || queue == 0 {
        return Err(Failure::NoManager);
    }
    if word(engine, holder) != engine.at(super::super::LOADER_TABLE) {
        return Err(Failure::UnknownClass("loader"));
    }
    if word(engine, definition.0) != engine.at(super::super::DEFINITION_TABLE) {
        return Err(Failure::UnknownClass("definition"));
    }
    let (state_of, create, release) = (
        engine.at(super::super::LOADER_STATE.function),
        engine.at(super::super::DEFINITION_CREATE.function),
        engine.at(super::super::STATE_RELEASE.rva),
    );
    let mut address = 0u64;
    // SAFETY: the functions of the checked slots, on the objects of their classes (checked just
    // above); the parameters live on this frame; the state's reference is let go after, as the
    // game does.
    unsafe {
        guarded(&mut || {
            let state_of: unsafe extern "C" fn(u64, u32) -> u64 =
                std::mem::transmute(state_of as usize);
            let create: unsafe extern "C" fn(u64, *const u8, u8, u64, u64) -> u64 =
                std::mem::transmute(create as usize);
            let release: unsafe extern "C" fn(u64) = std::mem::transmute(release as usize);
            let state = state_of(holder, ACTION_CONTROL);
            address = create(definition.0, params.as_ptr(), 0, state, queue);
            if state != 0 {
                release(state);
            }
        })
    }?;
    if address == 0 {
        return Err(Failure::NoInstance);
    }
    let movie = Movie {
        address,
        root: word(engine, address + layout::ROOT),
    };
    // SAFETY: the caller's promise; the new instance is ours.
    match unsafe { movie.first_steps(engine, viewport) } {
        Ok(()) => Ok(movie),
        Err(failure) => {
            // SAFETY: as above.
            unsafe { movie.release(engine) };
            Err(failure)
        }
    }
}
