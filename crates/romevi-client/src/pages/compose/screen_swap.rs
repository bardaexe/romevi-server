// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's views of its own screens made on textures of ours: the device's
//! `CreateShaderResourceView` hooked once a game run, and the textures it is pointed at.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use romevi_session::nui::dui::PHONE_SCREEN;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::device::Texture;
use super::phone_screen::{OURS, SHOWING, screen_view};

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

/// The device's `CreateShaderResourceView` replaced by [`on_view`], once a game run. Whether it
/// is.
///
/// # Safety
/// `device` is the game's live device.
pub(super) unsafe fn hook(device: &ID3D12Device) -> bool {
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

/// Our texture: the phone screen's size, in bytes viewed as plain or sRGB colours, readable by
/// pixel shaders (as [`upload`] leaves a texture it fills).
pub(super) fn texture(device: &ID3D12Device) -> windows::core::Result<Texture> {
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
