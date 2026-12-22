// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's page on the game phone's own screen (`dui:SetOnPhone`).
//!
//! The game draws the phone's screen into a render target of its own, twice as tall as it is
//! wide, made again each time the phone comes out, and the phone's model samples it through a
//! shader resource view. While a DUI is on the phone, the views the game makes of such a target
//! ([`is_screen`]) are made on a texture of ours instead ([`on_view`], in the device's
//! `CreateShaderResourceView`), and the DUI's picture is copied into that texture at each
//! present when it changed. So the page shows from the next time the phone comes out, on every
//! phone, and the game's own screen comes back the next time after it is off.
//!
//! The device's method is hooked the first time a DUI goes on the phone; our texture is never
//! let go (a view the game keeps may name it). Which targets are the phone's screen, and that the
//! game samples the view it makes at the pull-out, need checking in the game.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use romevi_session::nui::dui::PHONE_SCREEN;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::device::Texture;
use super::upload::{Uploads, upload};
use crate::pages::dui::Memory;

/// `ID3D12Device::CreateShaderResourceView`'s place in the device's vtable (d3d12.h): after
/// IUnknown's three methods, ID3D12Object's four and the device's own eleven before it.
const CREATE_SHADER_RESOURCE_VIEW: usize = 18;
/// The narrowest and widest render target taken for the phone's screen, in pixels.
const SCREEN_WIDTHS: (u64, u64) = (256, 1024);
/// The phone's screen is this many times as tall as it is wide.
const SCREEN_TALL: u64 = 2;

/// `CreateShaderResourceView(device, resource, desc, handle)`; the handle is one pointer.
type CreateView = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    *const D3D12_SHADER_RESOURCE_VIEW_DESC,
    usize,
);

/// The device's `CreateShaderResourceView` before ours, 0 until hooked.
static ORIGINAL_VIEW: AtomicUsize = AtomicUsize::new(0);
/// Whether hooking was tried (once a game run), and whether it took.
static TRIED: AtomicBool = AtomicBool::new(false);
static HOOKED: AtomicBool = AtomicBool::new(false);
/// Our texture (its `ID3D12Resource`), 0 before it is made.
static OURS: AtomicUsize = AtomicUsize::new(0);
/// Whether the game's views of its phone screen are made on ours now.
static SHOWING: AtomicBool = AtomicBool::new(false);

/// Our texture and the upload buffers it is filled through, for the device they are made on.
struct Screen {
    device: usize,
    texture: Option<Texture>,
    uploads: Uploads,
}

// SAFETY: D3D12 objects are free-threaded; the rest is plain data behind the mutex.
unsafe impl Send for Screen {}

static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);
/// Textures of a device that is gone: never let go, as a view the game keeps may name one.
static RETIRED: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// Whether a resource of `desc` is the phone's screen: a 2D render target of red, green, blue
/// and alpha bytes, [`SCREEN_TALL`] times as tall as wide.
pub(super) fn is_screen(desc: &D3D12_RESOURCE_DESC) -> bool {
    let rgba = [
        DXGI_FORMAT_R8G8B8A8_TYPELESS,
        DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
    ];
    desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && (desc.Flags.0 & D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET.0) != 0
        && desc.DepthOrArraySize == 1
        && (SCREEN_WIDTHS.0..=SCREEN_WIDTHS.1).contains(&desc.Width)
        && u64::from(desc.Height) == desc.Width * SCREEN_TALL
        && rgba.contains(&desc.Format)
}

/// The view made on our texture in place of one of the game's screen: one level, our bytes'
/// order, in sRGB when the game's view (or, without one, its target) reads in sRGB.
pub(super) fn view_on_ours(
    game: Option<&D3D12_SHADER_RESOURCE_VIEW_DESC>,
    target: DXGI_FORMAT,
) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    let srgb = game.map_or(target, |view| view.Format) == DXGI_FORMAT_R8G8B8A8_UNORM_SRGB;
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: if srgb {
            DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
        } else {
            DXGI_FORMAT_B8G8R8A8_UNORM
        },
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV {
                MostDetailedMip: 0,
                MipLevels: 1,
                ..Default::default()
            },
        },
    }
}

/// The device's `CreateShaderResourceView`, ours: a view of the phone's screen is made on our
/// texture while a DUI is on the phone; every other view as the game asked.
unsafe extern "system" fn on_view(
    device: *mut c_void,
    resource: *mut c_void,
    desc: *const D3D12_SHADER_RESOURCE_VIEW_DESC,
    handle: usize,
) {
    // SAFETY: set before the slot was changed; the method that was there.
    let original: CreateView =
        unsafe { std::mem::transmute(ORIGINAL_VIEW.load(Ordering::Acquire)) };
    let ours = OURS.load(Ordering::Acquire);
    if SHOWING.load(Ordering::Acquire) && ours != 0 && resource as usize != ours {
        // SAFETY: the game's resource and description for the call, read only.
        if let Some(view) = unsafe { screen_view(resource, desc) } {
            // SAFETY: our live texture (never let go) and a description of it.
            return unsafe { original(device, ours as *mut c_void, &view, handle) };
        }
    }
    // SAFETY: as the game called it.
    unsafe { original(device, resource, desc, handle) }
}

/// Our view for a view of `resource` described by `desc`, when `resource` is the phone's
/// screen.
///
/// # Safety
/// `resource` is null or an `ID3D12Resource`; `desc` is null or a description, both live for
/// the call.
unsafe fn screen_view(
    resource: *mut c_void,
    desc: *const D3D12_SHADER_RESOURCE_VIEW_DESC,
) -> Option<D3D12_SHADER_RESOURCE_VIEW_DESC> {
    // SAFETY: the caller's resource, borrowed for the call.
    let resource = unsafe { ID3D12Resource::from_raw_borrowed(&resource) }?;
    // SAFETY: a live resource's description.
    let made = unsafe { resource.GetDesc() };
    // SAFETY: the caller's description, if any.
    let game = unsafe { desc.as_ref() };
    is_screen(&made).then(|| view_on_ours(game, made.Format))
}

/// The device's `CreateShaderResourceView` replaced by [`on_view`], once a game run. Whether it
/// is.
///
/// # Safety
/// `device` is the game's live device.
unsafe fn hook(device: &ID3D12Device) -> bool {
    if TRIED.swap(true, Ordering::AcqRel) {
        return HOOKED.load(Ordering::Acquire);
    }
    // SAFETY: a COM object starts with its vtable, which has the device's methods.
    let slot = unsafe { *(device.as_raw() as *const usize) }
        + CREATE_SHADER_RESOURCE_VIEW * std::mem::size_of::<usize>();
    // SAFETY: the vtable's slot, read before ours goes in so a call sees the method there.
    ORIGINAL_VIEW.store(unsafe { *(slot as *const usize) }, Ordering::Release);
    // SAFETY: an aligned slot of the device's vtable; one pointer-sized write.
    match unsafe { romevi_game::callhook::write_slot(slot, on_view as *const () as usize) } {
        Ok(was) => {
            ORIGINAL_VIEW.store(was, Ordering::Release);
            HOOKED.store(true, Ordering::Release);
            tracing::info!("phone screen: the game's views of the phone's screen are followed");
            true
        }
        Err(error) => {
            tracing::warn!("phone screen: pages cannot go on the phone's screen: {error}");
            false
        }
    }
}

/// No DUI on the phone this frame: the game's views are its own again.
pub(super) fn off() {
    SHOWING.store(false, Ordering::Release);
    crate::platform::phone_screen::set(false);
}

/// One present: the DUI on the phone (`memory`; none: [`off`]) copied into our texture when its
/// host drew a new picture, and the views followed once it holds one.
///
/// # Safety
/// As `Compose::draw`: an open list on the live `device`.
pub(super) unsafe fn frame(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    memory: Option<&Memory>,
    keep: &dyn Fn(*mut c_void),
) {
    // SAFETY: the caller's device.
    let hooked = memory.is_some() && unsafe { hook(device) };
    let Some(memory) = memory.filter(|_| hooked) else {
        off();
        return;
    };
    let mut slot = SCREEN.lock().unwrap_or_else(|e| e.into_inner());
    let Some(screen) = made_for(&mut slot, device) else {
        off();
        return;
    };
    // SAFETY: the caller's contract.
    if let Err(error) = unsafe { copy(device, list, screen, memory, keep) } {
        tracing::warn!("phone screen: a picture was not copied: {error}");
    }
    let Some(texture) = screen
        .texture
        .as_ref()
        .filter(|texture| texture.sequence != 0)
    else {
        return;
    };
    OURS.store(texture.resource.as_raw() as usize, Ordering::Release);
    SHOWING.store(true, Ordering::Release);
    crate::platform::phone_screen::set(true);
}

/// The DUI's newest picture into our texture, when it is new and of the phone's size.
///
/// # Safety
/// As [`frame`].
unsafe fn copy(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    screen: &mut Screen,
    memory: &Memory,
    keep: &dyn Fn(*mut c_void),
) -> windows::core::Result<()> {
    let Some(peek) = memory.0.peek() else {
        return Ok(());
    };
    let new = screen
        .texture
        .as_ref()
        .is_some_and(|texture| texture.sequence != peek.sequence);
    if !new || (peek.width, peek.height) != PHONE_SCREEN {
        return Ok(());
    }
    // SAFETY: the caller's contract; our texture has the picture's size, so it stays ours.
    unsafe {
        upload(
            device,
            list,
            &mut screen.texture,
            &mut screen.uploads,
            &mut |rows, pitch| memory.0.read_rows(peek, rows, pitch).is_some(),
            (peek.width, peek.height, peek.sequence),
            keep,
        )
    }
}

/// Our screen for `device`, made the first time (a texture of another device is retired).
fn made_for<'a>(slot: &'a mut Option<Screen>, device: &ID3D12Device) -> Option<&'a mut Screen> {
    let raw = device.as_raw() as usize;
    if let Some(old) = slot.take_if(|screen| screen.device != raw) {
        let mut retired = RETIRED.lock().unwrap_or_else(|e| e.into_inner());
        retired.extend(
            old.texture
                .map(|texture| texture.resource.into_raw() as usize),
        );
    }
    if slot.is_none() {
        match texture(device) {
            Ok(texture) => {
                *slot = Some(Screen {
                    device: raw,
                    texture: Some(texture),
                    uploads: Uploads::default(),
                });
            }
            Err(error) => tracing::warn!("phone screen: no texture for the screen: {error}"),
        }
    }
    slot.as_mut()
}

/// Our texture: the phone screen's size, in bytes viewed as plain or sRGB colours, readable by
/// pixel shaders (as [`upload`] leaves a texture it fills).
fn texture(device: &ID3D12Device) -> windows::core::Result<Texture> {
    let (width, height) = PHONE_SCREEN;
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: plain creation of a texture.
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_DEFAULT,
                ..Default::default()
            },
            D3D12_HEAP_FLAG_NONE,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: u64::from(width),
                Height: height,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_B8G8R8A8_TYPELESS,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                ..Default::default()
            },
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            None,
            &mut made,
        )?
    };
    Ok(Texture {
        resource: made.ok_or_else(windows::core::Error::empty)?,
        width,
        height,
        sequence: 0,
    })
}
