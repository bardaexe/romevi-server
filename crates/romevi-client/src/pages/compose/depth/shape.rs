// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which of the game's depth textures can hold the world's depth, and how one is copied and read.

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// How much larger than the drawn picture its texture may be, for a game that draws fewer pixels
/// than it has room for.
const MOST_ROOM: u64 = 2;

/// The formats a depth picture is copied and read as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Family {
    pub(super) copied: DXGI_FORMAT,
    pub(super) read: DXGI_FORMAT,
}

impl Family {
    /// `format`'s; none for one the world's depth does not fit in (16 and 24 bits are too coarse
    /// for the distances the game draws).
    fn of(format: DXGI_FORMAT) -> Option<Self> {
        match format {
            DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_D32_FLOAT => Some(Self {
                copied: DXGI_FORMAT_R32_TYPELESS,
                read: DXGI_FORMAT_R32_FLOAT,
            }),
            DXGI_FORMAT_R32G8X24_TYPELESS | DXGI_FORMAT_D32_FLOAT_S8X24_UINT => Some(Self {
                copied: DXGI_FORMAT_R32G8X24_TYPELESS,
                read: DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS,
            }),
            _ => None,
        }
    }
}

/// The size and formats of the copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Shape {
    pub(super) width: u64,
    pub(super) height: u32,
    pub(super) family: Family,
}

impl Shape {
    /// A depth texture's, when the world can be drawn into it at `size`.
    pub(super) fn of(desc: &D3D12_RESOURCE_DESC, size: [u32; 2]) -> Option<Self> {
        let [width, height] = size.map(u64::from);
        let holds = |side: u64, drawn: u64| (drawn..=drawn * MOST_ROOM).contains(&side);
        (desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
            && desc.DepthOrArraySize == 1
            && desc.SampleDesc.Count == 1
            && holds(desc.Width, width)
            && holds(u64::from(desc.Height), height))
        .then_some(())?;
        Some(Self {
            width: desc.Width,
            height: desc.Height,
            family: Family::of(desc.Format)?,
        })
    }
}
