// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! The game runtime's side of the contract, version 1: what it passes to `romevi_attach_host_v1`
//! and the UI callbacks. Layouts are fixed by the runtime (larp-hle `romevi_host/abi.rs` and
//! `ui/bitmap.rs`); the asserts below keep them byte-for-byte.

pub mod runtimes;

/// The registers a hook sees before the hooked code runs, in the runtime's order.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Regs {
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rax: u64,
    pub flags: u64,
    pub ret: u64,
}

pub type Before = unsafe extern "C" fn(*mut Regs);

/// The host table. Only valid during `romevi_attach_host_v1`; hooks may only be registered then.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostV1 {
    pub version: u32,
    pub size: u32,
    /// Where the game's executable is mapped, and how big it is.
    pub image_base: u64,
    pub image_size: u64,
    /// BLAKE3 of the original executable: the adapter only patches the build it knows.
    pub image_blake3: [u8; 32],
    /// Copy `length` bytes (at most 1 MiB) from `address`; 1 when all were read.
    pub read: unsafe extern "C" fn(u64, *const u8, usize) -> u32,
    /// Run `before` at a function entry whose first bytes equal `expected` (5..=64 bytes).
    pub hook: unsafe extern "C" fn(u64, *const u8, usize, Before) -> i32,
    /// Run `before` ahead of the call at `site`, which must call `target`.
    pub redirect: unsafe extern "C" fn(u64, u64, Before) -> i32,
    /// Make the call at `site` (to `target`) call `replacement` instead.
    pub replace: unsafe extern "C" fn(u64, u64, u64) -> i32,
    /// Bit 0: a game menu or pause is open; bit 1: the map; bit 2: the weapon wheel.
    pub native_ui: extern "C" fn() -> u32,
}

pub const HOST_VERSION: u32 = 1;

/// Input for one UI frame (`romevi_ui_bitmap_v1`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct UiInput {
    pub size: u32,
    pub version: u32,
    /// Keys pressed since the last frame, encoded by the runtime (see `ui::keys`).
    pub keys: *const u32,
    pub count: usize,
    pub pads: u32,
    /// Bit 0: game input is blocked; bit 1: the game window is not in front.
    pub flags: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    pub wheel: i32,
}

/// What the UI drew this frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// 1: a full-screen panel (BGRA); 2: text rows; 3: a status strip; 4: a panel at its own size
    /// that takes input; 5: the same, with game input left alone.
    pub kind: u32,
    pub reserved: u32,
}

/// Return values of the bitmap callback, besides a byte count.
pub mod result {
    /// Nothing shown, but game input stays captured (a menu between frames).
    pub const CAPTURE: isize = 0;
    /// Nothing to show; game input is free.
    pub const HIDDEN: isize = -1;
    /// Busy: keep the last frame and capture state.
    pub const KEEP: isize = -2;
    /// Keep the panel shown earlier (kind 4) and its capture.
    pub const KEEP_CAPTURE: isize = -3;
    /// Hide everything and release input.
    pub const RELEASE: isize = -4;
    /// Keep the panel shown earlier (kind 5); the game keeps its input.
    pub const KEEP_PASSIVE: isize = -5;
}

const _: () = assert!(std::mem::size_of::<Regs>() == 72);
const _: () = assert!(std::mem::size_of::<HostV1>() == 96);
const _: () = assert!(std::mem::size_of::<UiInput>() == 56);
const _: () = assert!(std::mem::size_of::<Frame>() == 16);
