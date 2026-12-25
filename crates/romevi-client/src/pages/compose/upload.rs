// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The picture from the host's shared memory uploaded to the texture.

use std::ffi::c_void;

use romevi_nui::shm::{Part, Picture, Shared};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::device::{Texture, transition};
use super::photo::only_ours;

/// The upload buffers kept for the next pictures once the graphics card has read them. While it is
/// far behind there are more, one for each picture on its way.
pub(super) const UPLOADS: usize = 4;

/// A picture's pixel: BGRA, a byte each.
const PIXEL_BYTES: usize = 4;

/// The upload buffers of pictures of one size, used again instead of one made for each picture
/// (8 MB at 1080p, with every frame while a page moves). A buffer is written again only
/// when nobody keeps it any more ([`super::Present::keep`]), so when the lists that read it have run: a
/// frame still on its way never shows part of a later picture.
#[derive(Default)]
pub(super) struct Uploads {
    /// Their size in bytes.
    size: u64,
    pub(super) buffers: Vec<ID3D12Resource>,
    /// How many were made, in all.
    pub(super) made: u32,
}

impl Uploads {
    /// A buffer for the next upload, of `size` bytes: one the graphics card is done with, else a
    /// new one. At another size all are new; the old ones go to `keep`, as a list still running
    /// may read them.
    ///
    /// # Safety
    /// As [`upload`].
    unsafe fn next(
        &mut self,
        device: &ID3D12Device,
        size: u64,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<ID3D12Resource> {
        if size != self.size {
            for old in self.buffers.drain(..) {
                keep(old.as_raw());
            }
            self.size = size;
        }
        let mut free = 0;
        self.buffers.retain(|buffer| {
            // SAFETY: a live buffer of ours.
            let done = unsafe { only_ours(buffer) };
            free += usize::from(done);
            !done || free <= UPLOADS
        });
        // SAFETY: as above.
        let done = |buffer: &&ID3D12Resource| unsafe { only_ours(buffer) };
        if let Some(buffer) = self.buffers.iter().find(done) {
            return Ok(buffer.clone());
        }
        let buffer = upload_buffer(device, size)?;
        self.buffers.push(buffer.clone());
        self.made += 1;
        Ok(buffer)
    }
}

/// A buffer of `size` bytes the processor writes and the graphics card reads.
fn upload_buffer(device: &ID3D12Device, size: u64) -> windows::core::Result<ID3D12Resource> {
    let mut buffer: Option<ID3D12Resource> = None;
    // SAFETY: plain creation of an upload buffer.
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_UPLOAD,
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
            D3D12_RESOURCE_STATE_GENERIC_READ,
            None,
            &mut buffer,
        )?;
    }
    buffer.ok_or_else(windows::core::Error::empty)
}

/// `pixels` (premultiplied BGRA rows, `width` wide) into `memory`, a row every `pitch` bytes.
pub(super) fn copy_rows(pixels: &[u8], width: u32, memory: &mut [u8], pitch: usize) -> bool {
    let row = width as usize * PIXEL_BYTES;
    for (line, to) in pixels.chunks_exact(row).zip(memory.chunks_mut(pitch)) {
        to[..row].copy_from_slice(line);
    }
    true
}

/// The picture an upload puts into a texture.
#[derive(Clone, Copy)]
pub(super) struct Fill {
    width: u32,
    height: u32,
    /// Its number and when it was begun, as its host says; 0 for one of our own.
    sequence: u64,
    begun: u64,
    /// What of it the texture, which has its size, does not hold yet; none: all of it.
    part: Option<Part>,
}

impl Fill {
    /// All of a picture of our own.
    pub(super) fn whole(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            sequence: 0,
            begun: 0,
            part: None,
        }
    }

    /// All of a host's picture.
    pub(super) fn of(picture: &Picture) -> Self {
        Self {
            sequence: picture.sequence,
            begun: picture.begun,
            ..Self::whole(picture.width, picture.height)
        }
    }
}

/// Put `peek`, the newest picture in `memory`, into `slot`'s texture: only what differs from the
/// one it holds, when that came from the same memory (`same`). Whether it is there; not when the
/// host wrote meanwhile (the next frame tries again).
///
/// # Safety
/// As [`upload`].
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn take(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    slot: &mut Option<Texture>,
    uploads: &mut Uploads,
    memory: &Shared,
    (peek, same): (Picture, bool),
    keep: &dyn Fn(*mut c_void),
) -> windows::core::Result<bool> {
    let held = slot.as_mut().filter(|held| {
        same && held.sequence != 0 && (held.width, held.height) == (peek.width, peek.height)
    });
    let mut part = None;
    if let Some(held) = held {
        part = memory.changed_since(held.sequence, peek);
        if part.is_some_and(|part| part.is_empty()) {
            (held.sequence, held.begun) = (peek.sequence, peek.begun);
            return Ok(true);
        }
    }
    let read = part.unwrap_or(Part::whole(peek.width, peek.height));
    let mut taken = false;
    let mut fill = |rows: &mut [u8], pitch: usize| {
        taken = memory.read_part(peek, read, rows, pitch).is_some();
        taken
    };
    let picture = Fill {
        part,
        ..Fill::of(&peek)
    };
    // SAFETY: the caller's contract.
    unsafe { upload(device, list, slot, uploads, &mut fill, picture, keep) }?;
    Ok(taken)
}

/// Put a picture (premultiplied BGRA) into `slot`'s texture (made, or made again at a new size),
/// through the next buffer of `uploads`: `fill` writes its rows into the upload memory, a row every
/// `pitch` bytes, and says `false` when it could not (then nothing changes).
///
/// # Safety
/// `list` is open on `device`; `keep` keeps what it is given until `list` has run.
pub(super) unsafe fn upload(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    slot: &mut Option<Texture>,
    uploads: &mut Uploads,
    fill: &mut dyn FnMut(&mut [u8], usize) -> bool,
    picture: Fill,
    keep: &dyn Fn(*mut c_void),
) -> windows::core::Result<()> {
    let (width, height) = (picture.width, picture.height);
    let row = width as usize * PIXEL_BYTES;
    let pitch = row.next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT as usize);
    // SAFETY: the caller's contract.
    let buffer = unsafe { uploads.next(device, (pitch * height as usize) as u64, keep) }?;
    // SAFETY: the buffer holds `pitch` bytes for each of `height` rows, mapped for the length
    // of the fill.
    let filled = unsafe {
        let mut data = std::ptr::null_mut();
        buffer.Map(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }), Some(&mut data))?;
        let memory = std::slice::from_raw_parts_mut(data.cast::<u8>(), pitch * height as usize);
        let filled = fill(memory, pitch);
        buffer.Unmap(0, None);
        filled
    };
    if !filled {
        return Ok(());
    }
    let fresh = slot
        .as_ref()
        .is_none_or(|t| (t.width, t.height) != (width, height));
    if fresh {
        // The one before stays when no new one can be made.
        let new = texture(device, width, height)?;
        if let Some(old) = slot.replace(new) {
            // A list still running may read it.
            keep(old.resource.as_raw());
        }
    }
    let Some(texture) = slot.as_mut() else {
        return Ok(());
    };
    let part = picture.part.filter(|_| !fresh);
    let part = part.unwrap_or(Part::whole(width, height));
    // SAFETY: an open list; a new texture is a copy destination, ours otherwise rests readable;
    // the buffer is kept until the list ran.
    unsafe { copy(list, (&buffer, pitch), texture, fresh, part) };
    keep(buffer.as_raw());
    (texture.sequence, texture.begun) = (picture.sequence, picture.begun);
    Ok(())
}

/// Copy `part` of the picture in `buffer`, a row every `pitch` bytes, to its place in `texture`, which
/// pixel shaders can read after it (and, but for a `fresh` one, before it).
///
/// # Safety
/// `list` is open; `texture` is a copy destination when `fresh`, else readable by pixel shaders;
/// both hold the part, and live until the list has run.
unsafe fn copy(
    list: &ID3D12GraphicsCommandList,
    (buffer, pitch): (&ID3D12Resource, usize),
    texture: &Texture,
    fresh: bool,
    part: Part,
) {
    let (from, to) = locations(buffer, texture, pitch);
    let cut = D3D12_BOX {
        left: part.left,
        top: part.top,
        front: 0,
        right: part.right,
        bottom: part.bottom,
        back: 1,
    };
    let (readable, written) = (
        D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        D3D12_RESOURCE_STATE_COPY_DEST,
    );
    // SAFETY: the caller's contract.
    unsafe {
        if !fresh {
            list.ResourceBarrier(&[transition(&texture.resource, readable, written)]);
        }
        list.CopyTextureRegion(&to, part.left, part.top, 0, &from, Some(&cut));
        list.ResourceBarrier(&[transition(&texture.resource, written, readable)]);
    }
}

/// A texture for pictures of `width` x `height`, a copy destination.
fn texture(device: &ID3D12Device, width: u32, height: u32) -> windows::core::Result<Texture> {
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
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                ..Default::default()
            },
            D3D12_RESOURCE_STATE_COPY_DEST,
            None,
            &mut made,
        )?
    };
    Ok(Texture {
        resource: made.ok_or_else(windows::core::Error::empty)?,
        width,
        height,
        sequence: 0,
        begun: 0,
    })
}

/// Where a copy reads (`buffer`, rows `pitch` bytes apart) and writes (`texture`).
fn locations(
    buffer: &ID3D12Resource,
    texture: &Texture,
    pitch: usize,
) -> (D3D12_TEXTURE_COPY_LOCATION, D3D12_TEXTURE_COPY_LOCATION) {
    let from = D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: a borrowed pointer the location never releases.
        pResource: unsafe { std::mem::transmute_copy(buffer) },
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: 0,
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    Width: texture.width,
                    Height: texture.height,
                    Depth: 1,
                    RowPitch: pitch as u32,
                },
            },
        },
    };
    let to = D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: as above.
        pResource: unsafe { std::mem::transmute_copy(&texture.resource) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            SubresourceIndex: 0,
        },
    };
    (from, to)
}
