// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A photo of the frame for the server (`crate::pages::photo`): at a present, before anything is
//! drawn into the back buffer, its picture is copied into a buffer the processor can read, on
//! the list the runtime lends. The runtime keeps its own reference to the buffer until that list
//! has run ([`super::Present::keep`]); once it let go, the copy is done and the buffer is read.
//! Nothing waits on the graphics card.
//!
//! A photo from a place (`crate::pages::photo_hold`) is begun here, and each of its steps is done
//! here at its present: the player's view kept and laid over the frames ([`super::cover`]) and the
//! frame the camera shows copied as the photo, as any other.
//!
//! Needs an in-game check: that the runtime lets go of what it keeps only once the list has run
//! on the graphics card (the copy is read only then), and the back buffer formats of the game.

use std::ffi::c_void;
use std::sync::Mutex;
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{IUnknown, IUnknown_Vtbl, Interface};

use super::device::transition;
use super::{Present, cover};
use crate::pages::photo::{self, Frame, Layout};
use crate::pages::photo_hold::{self, Photo, Place, Step};
use romevi_session::photo::{Ask, Camera};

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

/// Whether a photo is asked for, one copied waits to be read, or a photo from a place runs.
pub(super) fn wanted() -> bool {
    photo::waiting()
        || photo_hold::busy()
        || SHOT.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// At a present, before anything is drawn: a photo from a place goes a step on, a copy finished
/// is read, and a photo asked for is copied (or, from a place, begun). `present` is the
/// runtime's, checked usable.
///
/// # Safety
/// As `super::draw::present`, before anything is drawn into the back buffer; `keep` hands
/// objects to the runtime.
pub(super) unsafe fn frame(present: &Present, keep: &dyn Fn(*mut c_void)) {
    let now = Instant::now();
    // SAFETY: the caller's contract.
    let lent = unsafe { super::draw::lent(present) }.map(|(device, list, target)| Lent {
        device,
        list,
        target,
        present,
        keep,
    });
    // SAFETY: the caller's contract: an open list, nothing drawn yet.
    unsafe { held(lent.as_ref(), now) };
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
    let Some(lent) = lent else {
        return;
    };
    if photo_hold::busy() {
        return;
    }
    let Some(ask) = photo::next() else {
        return;
    };
    if let Some(camera) = ask.camera {
        begin(&lent, &ask, camera, now);
        return;
    }
    // SAFETY: an open list on the lent device and the back buffer in the render-target state.
    match unsafe { copy(&lent, &ask) } {
        Ok(shot) => *slot = Some(shot),
        Err(why) => photo::failed(ask.id, &why),
    }
}

/// The step of the photo from a place under way at this present, if one is: the player's view
/// kept, the frame covered with it, the photo taken, or the screen let go.
///
/// # Safety
/// As [`frame`].
unsafe fn held(lent: Option<&Lent<'_>>, now: Instant) {
    let step = photo_hold::with(|hold| hold.at_present(now));
    let done = match (step, lent) {
        (Step::Nothing, _) => Ok(()),
        (Step::LetGo, _) => {
            cover::let_go();
            Ok(())
        }
        (_, None) => Err("the game's frame could not be covered".to_owned()),
        // SAFETY: the caller's contract.
        (Step::Keep, Some(lent)) => unsafe { cover::keep(lent) },
        // SAFETY: as above.
        (Step::Cover, Some(lent)) => unsafe { cover::cover(lent) },
        (Step::Take { id, width }, Some(lent)) => {
            // SAFETY: as above; the photo is copied before the frame is covered.
            unsafe {
                take(lent, id, width);
                cover::cover(lent)
            }
        }
    };
    if let Err(why) = done {
        photo_hold::with(|hold| ((), hold.lost(&why)));
        cover::let_go();
    }
}

/// A photo from a place begun, when the frame can be read and its camera shown: the hold keeps
/// the player's view at the next present.
fn begin(lent: &Lent<'_>, ask: &Ask, camera: Camera, now: Instant) {
    if lent.present.color != 0 {
        return photo::failed(ask.id, "the game draws in HDR, which cannot be captured");
    }
    // SAFETY: a live resource.
    let format = unsafe { lent.target.GetDesc() }.Format;
    if layout_of(format).is_none() {
        return photo::failed(
            ask.id,
            &format!("the game's frame ({}) cannot be read", format.0),
        );
    }
    if !camera.is_sound() {
        return photo::failed(ask.id, "the camera's place is not one this game can show");
    }
    let held = Photo {
        id: ask.id,
        width: ask.width,
        place: Place {
            from: camera.from,
            look_at: camera.look_at,
            field_of_view: camera.field_of_view,
        },
    };
    if !photo_hold::with(|hold| (hold.begin(held, now), None)) {
        photo::failed(ask.id, "another photo is under way");
    }
}

/// The frame, as the game drew it from the camera, copied as photo `id`.
///
/// # Safety
/// As [`frame`].
unsafe fn take(lent: &Lent<'_>, id: u64, width: u32) {
    let ask = Ask {
        id,
        width,
        camera: None,
    };
    let mut slot = SHOT.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_some() {
        return photo::failed(id, "another photo is still being copied");
    }
    // SAFETY: the caller's contract.
    match unsafe { copy(lent, &ask) } {
        Ok(shot) => *slot = Some(shot),
        Err(why) => photo::failed(id, &why),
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

/// The back buffer copied into a buffer of ours, on the lent list.
///
/// # Safety
/// As [`frame`].
unsafe fn copy(lent: &Lent<'_>, ask: &Ask) -> Result<Shot, String> {
    // SAFETY: the caller's contract.
    let copied = unsafe { copy_frame(lent, None) }?;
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
