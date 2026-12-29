// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages over the game: the framework draws the pages' picture into each frame the game
//! runtime presents.
//!
//! The runtime calls `romevi_present_v1` once a frame, after the game's own picture is in the
//! back buffer and before the runtime's own panels and the present, with the device, its open
//! command list, the back buffer (a render target) and how to keep something alive until that
//! list has run. Everything page-specific is here: the texture the picture goes in, the
//! pipeline that blends it over the frame (premultiplied alpha; SDR or HDR10), and when to draw.
//! The picture comes from `romevi-nui.exe` through shared memory (`crate::pages::host`).
//!
//! The pages in the world (`crate::pages::dui`) are drawn into the game's own picture before its
//! HUD ([`scene`], [`quads`]), behind what the game drew nearer to the camera ([`depth`]). Where
//! that picture is not found they are drawn here, under the pages over the screen; a runtime that
//! calls `romevi_present_world_v1` before it lays the game's HUD over the picture has them under
//! that even then. The framework's own notice (`crate::pages::notice`, such as the reconnect
//! countdown) is drawn here too, over the pages, with the same pipeline into a panel of the frame. It needs no pages'
//! host: it shows when no page exists and when the host is down. So is the voice's sign
//! (`crate::pages::voice_badge`), over everything in its corner. A DUI on the game phone's own
//! screen is copied into the texture the phone shows ([`phone_screen`]), and a DUI on a game
//! model's own screen into the texture that screen shows ([`model_screen`]); both through the
//! device's view hook ([`screen_swap`]). A photo of the frame for the
//! server is copied before anything is drawn ([`photo`]); while one is taken from a place, the
//! player's own view is laid over the frames before anything is drawn ([`cover`]). A screen
//! recording's frames are copied as a photo is ([`grab`]). The player's own overlay
//! (`crate::pages::social`) is drawn last, over all of it ([`overlay`]), and until its page is there its
//! place ([`opening`]).

use std::ffi::c_void;

/// What the runtime hands over each frame (`romevi_present_v1`).
#[repr(C)]
pub struct Present {
    pub size: u32,
    pub version: u32,
    /// `ID3D12Device`.
    pub device: *mut c_void,
    /// `ID3D12GraphicsCommandList`, open; it runs before the frame is presented.
    pub list: *mut c_void,
    /// `ID3D12Resource`: the back buffer, in `D3D12_RESOURCE_STATE_RENDER_TARGET`; leave it so.
    pub target: *mut c_void,
    /// The back buffer's `DXGI_FORMAT`.
    pub format: u32,
    pub width: u32,
    pub height: u32,
    /// 0: SDR; 1: HDR10 (PQ, BT.2020).
    pub color: u32,
    /// SDR white on an HDR10 output, in nits.
    pub paper_white: f32,
    /// Hands `object` (a D3D12 object) to the runtime, which keeps a reference until `list`
    /// has run.
    pub keep: Option<unsafe extern "C" fn(context: *mut c_void, object: *mut c_void)>,
    pub keep_context: *mut c_void,
}

pub(super) const VERSION: u32 = 1;

// The runtime's ABI: 72 bytes.
const _: () = assert!(std::mem::size_of::<Present>() == 72);

mod badge;
mod blit;
mod card;
mod cover;
mod depth;
mod device;
mod draw;
mod grab;
mod model_screen;
mod opening;
mod overlay;
mod phone_copy;
mod phone_screen;
mod photo;
mod quads;
mod scene;
mod screen_swap;
mod shapes;
mod tally;
#[cfg(test)]
mod tests;
mod upload;
mod world;

pub(crate) use depth::want as follow_depth;
pub(crate) use device::{takes_nothing, transition, warm};
pub use draw::{drawn_lately, missed, present, skip, wanted};
pub(crate) use tally::behind;
#[cfg(test)]
pub(crate) use tally::{Said, taken};
#[cfg(test)]
pub(crate) use tests::FRAME_COUNT;
pub use world::present_world;
pub(crate) use world::world_seen;
#[cfg(test)]
mod opening_tests;
#[cfg(test)]
mod overlay_tests;
#[cfg(test)]
pub(crate) use overlay_tests::one_software_device;
