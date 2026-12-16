// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The picture from the host's shared memory uploaded to the texture.

use std::ffi::c_void;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::device::{Texture, transition};

/// Upload buffers in a ring ([`Uploads`]): a buffer is written again only this many uploads
/// later. A picture is uploaded at most once a frame, so by then the list that read it has run.
pub(super) const UPLOADS: usize = 4;

/// A picture's pixel: BGRA, a byte each.
const PIXEL_BYTES: usize = 4;

/// The upload buffers of pictures of one size, used in turn instead of one made for each
/// picture (8 MB at 1080p, about 30 times a second while a page moves).
#[derive(Default)]
pub(super) struct Uploads {
    /// Their size in bytes.
    size: u64,
    pub(super) buffers: Vec<ID3D12Resource>,
    /// The one used next, once all [`UPLOADS`] are made.
    next: usize,
    /// How many were made, in all.
    pub(super) made: u32,
}

impl Uploads {
    /// The buffer for the next upload, of `size` bytes: made while the ring is not full, else
    /// the one used longest ago. Another size starts a new ring; the old buffers go to `keep`,
    /// as a list still running may read them.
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
            self.next = 0;
        }
        if self.buffers.len() < UPLOADS {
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
            let buffer = buffer.ok_or_else(windows::core::Error::empty)?;
            self.buffers.push(buffer.clone());
            self.made += 1;
            return Ok(buffer);
        }
        let buffer = self.buffers[self.next % UPLOADS].clone();
        self.next = (self.next + 1) % UPLOADS;
        Ok(buffer)
    }
}

/// `pixels` (premultiplied BGRA rows, `width` wide) into `memory`, a row every `pitch` bytes.
pub(super) fn copy_rows(pixels: &[u8], width: u32, memory: &mut [u8], pitch: usize) -> bool {
    let row = width as usize * PIXEL_BYTES;
    for (line, to) in pixels.chunks_exact(row).zip(memory.chunks_mut(pitch)) {
        to[..row].copy_from_slice(line);
    }
    true
}

/// Put a picture (premultiplied BGRA, `width` x `height`, numbered `sequence`) into `slot`'s
/// texture (made, or made again at a new size), through the next buffer of `uploads`: `fill`
/// writes its rows into the upload memory, a row every `pitch` bytes, and says `false` when it
/// could not (then nothing changes).
///
/// # Safety
/// `list` is open on `device`; at most one upload a frame goes through `uploads`.
pub(super) unsafe fn upload(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    slot: &mut Option<Texture>,
    uploads: &mut Uploads,
    fill: &mut dyn FnMut(&mut [u8], usize) -> bool,
    (width, height, sequence): (u32, u32, u64),
    keep: &dyn Fn(*mut c_void),
) -> windows::core::Result<()> {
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
    if slot
        .as_ref()
        .is_some_and(|t| (t.width, t.height) != (width, height))
        && let Some(old) = slot.take()
    {
        // A list still running may read it.
        keep(old.resource.as_raw());
    }
    let fresh = slot.is_none();
    if fresh {
        *slot = Some(texture(device, width, height)?);
    }
    let Some(texture) = slot.as_mut() else {
        return Ok(());
    };
    let (from, to) = locations(&buffer, texture, pitch);
    // SAFETY: an open list; our texture rests readable by pixel shaders (a new one is a
    // copy destination) and holds the footprint; the buffer is kept until the list ran.
    unsafe {
        if !fresh {
            list.ResourceBarrier(&[transition(
                &texture.resource,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_COPY_DEST,
            )]);
        }
        list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        list.ResourceBarrier(&[transition(
            &texture.resource,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        )]);
    }
    keep(buffer.as_raw());
    texture.sequence = sequence;
    Ok(())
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
