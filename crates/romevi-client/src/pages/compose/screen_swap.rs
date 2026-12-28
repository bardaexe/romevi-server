// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's views of its own screens made on textures of ours: the device's
//! `CreateShaderResourceView` hooked once a game run, and the textures it is pointed at.
//!
//! Each view the game makes is offered to the screens in turn ([`MATCHERS`]: the phone's, then
//! the game models'); the first that takes it gives the texture and the description the view is
//! made of instead. A view none takes is made as the game asked.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::device::Texture;

/// A screen's say on a view the game is making of `resource`, described by `desc` (null: the
/// resource's own) at `handle`: our texture and the view of it to make instead, or none.
///
/// # Safety
/// `resource` is null or a live `ID3D12Resource`; `desc` is null or a description; both live
/// for the call.
pub(super) type Matcher = unsafe fn(
    *mut c_void,
    *const D3D12_SHADER_RESOURCE_VIEW_DESC,
    usize,
) -> Option<(usize, D3D12_SHADER_RESOURCE_VIEW_DESC)>;

/// The screens asked, in this order.
const MATCHERS: [Matcher; 2] = [super::phone_screen::matched, super::model_screen::matched];

/// `ID3D12Device::CreateShaderResourceView`'s place in the device's vtable (d3d12.h): after
/// IUnknown's three methods, ID3D12Object's four and the device's own eleven before it.
const CREATE_SHADER_RESOURCE_VIEW: usize = 18;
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
/// The device the hook was tried on.
static DEVICE: AtomicUsize = AtomicUsize::new(0);
/// Textures of a device that is gone: never let go, as a view the game keeps may name one.
pub(super) static RETIRED: Mutex<Vec<usize>> = Mutex::new(Vec::new());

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

/// The device's `CreateShaderResourceView`, ours: a view one of the screens takes is made on its
/// texture; every other view as the game asked.
unsafe extern "system" fn on_view(
    device: *mut c_void,
    resource: *mut c_void,
    desc: *const D3D12_SHADER_RESOURCE_VIEW_DESC,
    handle: usize,
) {
    // SAFETY: set before the slot was changed; the method that was there.
    let original: CreateView =
        unsafe { std::mem::transmute(ORIGINAL_VIEW.load(Ordering::Acquire)) };
    super::model_screen::seen(resource, handle);
    for matcher in MATCHERS {
        // SAFETY: the game's resource, description and handle for the call, read only. A panic
        // reads as no say: the view is made as the game asked.
        let said = std::panic::catch_unwind(|| unsafe { matcher(resource, desc, handle) });
        if let Ok(Some((ours, view))) = said {
            // SAFETY: a live texture of ours (let go only after every view of it was made
            // again) and a description of it.
            return unsafe { original(device, ours as *mut c_void, &view, handle) };
        }
    }
    // SAFETY: as the game called it.
    unsafe { original(device, resource, desc, handle) }
}

/// A view made with the device's own `CreateShaderResourceView` (not ours), once it is hooked:
/// for a screen that makes a view again at a handle the game made one at. Whether it was made.
///
/// # Safety
/// `device` is the live device the handle's heap is of; `resource` is a live resource that
/// `desc` describes a view of; `handle` is a descriptor the game made a view at.
pub(super) unsafe fn create_view(
    device: &ID3D12Device,
    resource: usize,
    desc: Option<&D3D12_SHADER_RESOURCE_VIEW_DESC>,
    handle: usize,
) -> bool {
    let original = ORIGINAL_VIEW.load(Ordering::Acquire);
    if !HOOKED.load(Ordering::Acquire) || original == 0 {
        return false;
    }
    // SAFETY: the method that was in the slot before ours.
    let original: CreateView = unsafe { std::mem::transmute(original) };
    let desc = desc.map_or(std::ptr::null(), std::ptr::from_ref);
    // SAFETY: the caller's promise (a null description is the resource's own view).
    unsafe { original(device.as_raw(), resource as *mut c_void, desc, handle) };
    true
}

/// The device's `CreateShaderResourceView` replaced by [`on_view`], once a game run. Whether it
/// is.
///
/// # Safety
/// `device` is the game's live device.
pub(super) unsafe fn hook(device: &ID3D12Device) -> bool {
    if TRIED.swap(true, Ordering::AcqRel) {
        return HOOKED.load(Ordering::Acquire);
    }
    DEVICE.store(device.as_raw() as usize, Ordering::Release);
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
            tracing::info!("screens: the game's views of its screens are followed");
            true
        }
        Err(error) => {
            tracing::warn!("screens: pages cannot go on the game's own screens: {error}");
            false
        }
    }
}

/// Whether [`hook`] was called in this game run.
pub(super) fn tried() -> bool {
    TRIED.load(Ordering::Acquire)
}

/// Whether `device` is the one the hook was put in on: the game's views it is told of are that
/// one's.
pub(super) fn is_hooked_device(device: &ID3D12Device) -> bool {
    DEVICE.load(Ordering::Acquire) == device.as_raw() as usize
}

/// Our texture of this size, in bytes viewed as plain or sRGB colours, readable by pixel shaders
/// (as `upload` leaves a texture it fills).
pub(super) fn texture(
    device: &ID3D12Device,
    (width, height): (u32, u32),
) -> windows::core::Result<Texture> {
    Ok(Texture {
        resource: resource(
            device,
            (width, height),
            DXGI_FORMAT_B8G8R8A8_TYPELESS,
            D3D12_RESOURCE_FLAG_NONE,
        )?,
        width,
        height,
        sequence: 0,
        begun: 0,
    })
}

/// One that is drawn on too, in the order of colours the game's own screens have: copies between
/// the two are of whole textures.
pub(super) fn screen_texture(
    device: &ID3D12Device,
    size: (u32, u32),
) -> windows::core::Result<ID3D12Resource> {
    let drawn_on = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    resource(device, size, DXGI_FORMAT_R8G8B8A8_TYPELESS, drawn_on)
}

fn resource(
    device: &ID3D12Device,
    (width, height): (u32, u32),
    format: DXGI_FORMAT,
    flags: D3D12_RESOURCE_FLAGS,
) -> windows::core::Result<ID3D12Resource> {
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
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Flags: flags,
                ..Default::default()
            },
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            None,
            &mut made,
        )?
    };
    made.ok_or_else(windows::core::Error::empty)
}
