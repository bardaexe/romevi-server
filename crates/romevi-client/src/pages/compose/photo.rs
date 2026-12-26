// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A photo of the frame for the server (`crate::pages::photo`): at a present, before anything is
//! drawn into the back buffer, its picture is copied into a buffer the processor can read, on
//! the list the runtime lends. The runtime keeps its own reference to the buffer until that list
//! has run ([`super::Present::keep`]); once it let go, the copy is done and the buffer is read.
//! Nothing waits on the graphics card.
//!
//! Needs an in-game check: that the runtime lets go of what it keeps only once the list has run
//! on the graphics card (the copy is read only then), and the back buffer formats of the game.

use std::ffi::c_void;
use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{IUnknown, IUnknown_Vtbl, Interface};

use super::Present;
use super::device::transition;
use crate::pages::photo::{self, Frame, Layout};
use romevi_session::photo::Ask;

/// A pixel of the back buffers read: four bytes.
const PIXEL_BYTES: u32 = 4;
/// The presents a copy may take before the photo is given up.
const MOST_PRESENTS: u32 = 600;
/// The references to the buffer left once the one taken to count them is let go, when the
/// runtime let go of its own: ours alone.
const OURS_ONLY: u32 = 1;

/// A copy made, waiting for its list to run.
struct Shot {
    ask: Ask,
    buffer: ID3D12Resource,
    width: u32,
    height: u32,
    pitch: u32,
    layout: Layout,
    /// Presents since the copy.
    waited: u32,
}

// SAFETY: D3D12 resources are free-threaded; the shot is only touched under its lock.
unsafe impl Send for Shot {}

static SHOT: Mutex<Option<Shot>> = Mutex::new(None);

/// How a back buffer's pixels are laid out, when they can be read.
pub(super) fn layout_of(format: DXGI_FORMAT) -> Option<Layout> {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM
        | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
        | DXGI_FORMAT_R8G8B8A8_TYPELESS => Some(Layout::Rgba8),
        DXGI_FORMAT_B8G8R8A8_UNORM
        | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
        | DXGI_FORMAT_B8G8R8A8_TYPELESS
        | DXGI_FORMAT_B8G8R8X8_UNORM => Some(Layout::Bgra8),
        DXGI_FORMAT_R10G10B10A2_UNORM => Some(Layout::Rgb10A2),
        _ => None,
    }
}

/// Whether a photo is asked for, or one copied waits to be read.
pub(super) fn wanted() -> bool {
    photo::waiting() || SHOT.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// At a present, before anything is drawn: a copy finished is read, and a photo asked for is
/// copied. `present` is the runtime's, checked usable.
///
/// # Safety
/// As `super::draw::present`, before anything is drawn into the back buffer; `keep` hands
/// objects to the runtime.
pub(super) unsafe fn frame(present: &Present, keep: &dyn Fn(*mut c_void)) {
    let mut slot = SHOT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(shot) = slot.as_mut() {
        shot.waited += 1;
        // SAFETY: our own buffer.
        if unsafe { only_ours(&shot.buffer) } {
            if let Some(shot) = slot.take() {
                read(shot);
            }
        } else if shot.waited > MOST_PRESENTS
            && let Some(shot) = slot.take()
        {
            photo::failed(shot.ask.id, "the game's frame was not copied in time");
        }
        return;
    }
    // SAFETY: the caller's contract.
    let Some((device, list, target)) = (unsafe { super::draw::lent(present) }) else {
        return;
    };
    let Some(ask) = photo::next() else {
        return;
    };
    // SAFETY: an open list on `device` and the back buffer in the render-target state.
    match unsafe { copy(device, list, target, present, &ask, keep) } {
        Ok(shot) => *slot = Some(shot),
        Err(why) => photo::failed(ask.id, &why),
    }
}

/// Whether the runtime let go of `buffer`: only our reference is left, so the lists it was kept
/// for have run.
///
/// # Safety
/// `buffer` is a live COM object.
pub(super) unsafe fn only_ours(buffer: &ID3D12Resource) -> bool {
    let Ok(counted) = buffer.cast::<IUnknown>() else {
        return false;
    };
    let raw = counted.into_raw();
    // SAFETY: every COM object's table starts with IUnknown's; this releases the reference the
    // cast took, and its answer is how many are left.
    let left = unsafe { ((**raw.cast::<*const IUnknown_Vtbl>()).Release)(raw) };
    left == OURS_ONLY
}

/// The back buffer copied into a buffer of ours, on `list`.
///
/// # Safety
/// As [`frame`].
unsafe fn copy(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    target: &ID3D12Resource,
    present: &Present,
    ask: &Ask,
    keep: &dyn Fn(*mut c_void),
) -> Result<Shot, String> {
    let lent = Lent {
        device,
        list,
        target,
        present,
        keep,
    };
    // SAFETY: the caller's contract.
    let copied = unsafe { copy_frame(&lent, None) }?;
    Ok(Shot {
        ask: ask.clone(),
        buffer: copied.buffer,
        width: copied.width,
        height: copied.height,
        pitch: copied.pitch,
        layout: copied.layout,
        waited: 0,
    })
}

/// What a present lends to copy its back buffer with.
pub(super) struct Lent<'a> {
    pub device: &'a ID3D12Device,
    pub list: &'a ID3D12GraphicsCommandList,
    pub target: &'a ID3D12Resource,
    pub present: &'a Present,
    pub keep: &'a dyn Fn(*mut c_void),
}

/// The back buffer copied, or to be read once its list has run.
pub(super) struct Copied {
    pub buffer: ID3D12Resource,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
    pub layout: Layout,
}

/// The bytes a row of the back buffer takes in a copy, and the bytes of the whole copy.
pub(super) fn copy_size(present: &Present) -> (u32, u64) {
    let pitch = (present.width * PIXEL_BYTES).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT);
    (pitch, u64::from(pitch) * u64::from(present.height))
}

/// The back buffer copied into `into` (a read-back buffer of at least [`copy_size`]'s bytes), or
/// into a new buffer, on the lent list. Refused in HDR and for a format that cannot be read.
///
/// # Safety
/// As [`frame`]: an open list on the lent device, before anything is drawn into the back buffer.
pub(super) unsafe fn copy_frame(
    lent: &Lent<'_>,
    into: Option<ID3D12Resource>,
) -> Result<Copied, String> {
    let Lent {
        device,
        list,
        target,
        present,
        keep,
    } = *lent;
    if present.color != 0 {
        return Err("the game draws in HDR, which cannot be captured".to_owned());
    }
    // SAFETY: a live resource.
    let format = unsafe { target.GetDesc() }.Format;
    let layout = layout_of(format)
        .ok_or_else(|| format!("the game's frame ({}) cannot be read", format.0))?;
    let (width, height) = (present.width, present.height);
    let (pitch, size) = copy_size(present);
    let buffer = match into {
        Some(buffer) => buffer,
        // SAFETY: plain creation of a buffer.
        None => unsafe { readback(device, size) }.map_err(|e| e.to_string())?,
    };
    let to = footprint(&buffer, format, (width, height), pitch);
    let from = D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: as above.
        pResource: unsafe { std::mem::transmute_copy(target) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            SubresourceIndex: 0,
        },
    };
    // SAFETY: an open list; the back buffer goes back to the render-target state it came in.
    unsafe {
        list.ResourceBarrier(&[transition(
            target,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        list.ResourceBarrier(&[transition(
            target,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
        )]);
    }
    keep(buffer.as_raw());
    Ok(Copied {
        buffer,
        width,
        height,
        pitch,
        layout,
    })
}

/// Where a copy of a `format` picture of `size` goes in `buffer`, rows `pitch` bytes apart.
fn footprint(
    buffer: &ID3D12Resource,
    format: DXGI_FORMAT,
    (width, height): (u32, u32),
    pitch: u32,
) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: a borrowed pointer the location never releases.
        pResource: unsafe { std::mem::transmute_copy(buffer) },
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: 0,
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                    Format: format,
                    Width: width,
                    Height: height,
                    Depth: 1,
                    RowPitch: pitch,
                },
            },
        },
    }
}

/// A buffer of `size` bytes the processor reads, a copy destination.
///
/// # Safety
/// `device` is live.
pub(super) unsafe fn readback(
    device: &ID3D12Device,
    size: u64,
) -> windows::core::Result<ID3D12Resource> {
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: plain creation of a buffer.
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_READBACK,
                ..Default::default()
            },
            D3D12_HEAP_FLAG_NONE,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: size,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_UNKNOWN,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            },
            D3D12_RESOURCE_STATE_COPY_DEST,
            None,
            &mut made,
        )?;
    }
    made.ok_or_else(windows::core::Error::empty)
}

/// The copy has run: its rows go to `crate::pages::photo`.
fn read(shot: Shot) {
    let length = shot.pitch as usize * shot.height as usize;
    // SAFETY: a read-back buffer of `length` bytes the graphics card is done with, mapped for
    // the length of the copy out.
    let rows = unsafe {
        let mut data = std::ptr::null_mut();
        if let Err(error) = shot.buffer.Map(0, None, Some(&mut data)) {
            photo::failed(shot.ask.id, &error.to_string());
            return;
        }
        let rows = std::slice::from_raw_parts(data.cast::<u8>(), length).to_vec();
        shot.buffer
            .Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
        rows
    };
    let frame = Frame {
        width: shot.width,
        height: shot.height,
        pitch: shot.pitch as usize,
        layout: shot.layout,
        rows,
    };
    photo::captured(shot.ask, frame);
}
