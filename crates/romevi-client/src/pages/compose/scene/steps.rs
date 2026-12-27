// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game's barriers say of a picture, and ours for it.

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::depth;
use super::choose::Step;

/// How a picture is used: when, for what, and in which layout.
pub(super) type Side = (
    D3D12_BARRIER_SYNC,
    D3D12_BARRIER_ACCESS,
    D3D12_BARRIER_LAYOUT,
);
pub(super) const DRAWN_INTO: Side = (
    D3D12_BARRIER_SYNC_RENDER_TARGET,
    D3D12_BARRIER_ACCESS_RENDER_TARGET,
    D3D12_BARRIER_LAYOUT_RENDER_TARGET,
);

/// Whether a texture of `desc` may be the world's picture, whatever its size: one level
/// that can be drawn into, with the finer steps the game keeps its coloured picture in.
pub(super) fn may_be(desc: &D3D12_RESOURCE_DESC) -> bool {
    desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && desc.Format == DXGI_FORMAT_R10G10B10A2_UNORM
        && desc.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET)
        && desc.DepthOrArraySize == 1
        && desc.MipLevels == 1
        && desc.SampleDesc.Count == 1
}

/// Whether `barrier` begins or ends the drawing into a picture.
pub(in crate::pages::compose) fn concerns(barrier: &D3D12_TEXTURE_BARRIER) -> bool {
    let drawing = D3D12_BARRIER_LAYOUT_RENDER_TARGET;
    (barrier.LayoutBefore == drawing) != (barrier.LayoutAfter == drawing)
}

/// What `barrier`, which [`concerns`] this, does to its picture.
pub(super) fn step(barrier: &D3D12_TEXTURE_BARRIER) -> Step {
    if barrier.LayoutBefore == D3D12_BARRIER_LAYOUT_UNDEFINED {
        Step::Anew
    } else if barrier.LayoutAfter == D3D12_BARRIER_LAYOUT_RENDER_TARGET || !readable(barrier) {
        Step::Again
    } else {
        Step::Done
    }
}

/// Whether what comes after `barrier` reads its picture.
fn readable(barrier: &D3D12_TEXTURE_BARRIER) -> bool {
    matches!(
        barrier.LayoutAfter,
        D3D12_BARRIER_LAYOUT_GENERIC_READ
            | D3D12_BARRIER_LAYOUT_SHADER_RESOURCE
            | D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_GENERIC_READ
            | D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_SHADER_RESOURCE
    )
}

/// Take `picture` `from` one use `to` another.
///
/// # Safety
/// `list` is open, and `picture` is live and as `from` says when it runs.
pub(super) unsafe fn turn(
    list: &ID3D12GraphicsCommandList7,
    picture: &ID3D12Resource,
    from: Side,
    to: Side,
) {
    let barrier = D3D12_TEXTURE_BARRIER {
        SyncBefore: from.0,
        SyncAfter: to.0,
        AccessBefore: from.1,
        AccessAfter: to.1,
        LayoutBefore: from.2,
        LayoutAfter: to.2,
        // SAFETY: a borrowed pointer; the barrier never releases it.
        pResource: unsafe { std::mem::transmute_copy(picture) },
        Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE {
            IndexOrFirstMipLevel: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
            ..Default::default()
        },
        Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
    };
    // SAFETY: the caller's contract.
    unsafe { depth::plain_barrier(list, &barrier) };
}
