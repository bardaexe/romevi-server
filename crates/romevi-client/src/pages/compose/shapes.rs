// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Rectangles with round corners over the frame, plain or filled with a part of a picture
//! (`crate::pages::opening`): the player's own overlay, and its place until its page is there. Each is
//! four corners and a few constants; nothing is uploaded for it.

use std::ffi::c_void;

use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::core::Interface;

use super::Present;
use super::device::{Compose, VIEWS};
use super::draw::{picture_view, scissor, viewport};
use crate::pages::notice::Panel;
use crate::pages::opening::Shape;

/// After the colour both share. A pixel is covered as far as it lies within the rectangle's round
/// outline, so corners are smooth and straight edges on whole pixels sharp.
pub(super) const SHADER: &str = r#"
cbuffer Shape : register(b0) {
    float4 rect;
    float4 part;
    float4 colour;
    float2 radii;
    uint pictured;
    float paper_white_nits;
    float2 frame;
    uint hdr;
};
Corner corner(uint i : SV_VertexID) {
    float2 share = float2(float(i & 1), float(i >> 1));
    float2 at = lerp(rect.xy, rect.zw, share);
    Corner c;
    c.uv = lerp(part.xy, part.zw, share);
    c.at = float4(at.x / frame.x * 2.0 - 1.0, 1.0 - at.y / frame.y * 2.0, 0.0, 1.0);
    return c;
}
float covered(float2 at) {
    float2 half_size = (rect.zw - rect.xy) * 0.5;
    float2 from_middle = at - (rect.xy + rect.zw) * 0.5;
    float radius = from_middle.y < 0.0 ? radii.x : radii.y;
    float2 past = abs(from_middle) - half_size + radius;
    float outside = length(max(past, 0.0)) + min(max(past.x, past.y), 0.0) - radius;
    return saturate(0.5 - outside);
}
float4 texel(Corner c) : SV_Target {
    float4 fill = float4(colour.rgb, 1.0);
    if (pictured != 0u) {
        fill *= picture.Sample(stretch, c.uv);
    }
    return to_frame(fill, paper_white_nits, hdr) * colour.a * covered(c.at.xy);
}
"#;

/// The shader's constants.
#[repr(C)]
struct Constants {
    shape: Shape,
    paper_white: f32,
    frame: [f32; 2],
    hdr: u32,
}

/// How many 32-bit constants that is.
pub(super) const CONSTANTS: u32 = (std::mem::size_of::<Constants>() / 4) as u32;

impl Compose {
    /// Draw `shapes` over the frame in their order, those with a picture filled from `resource`
    /// (in the pixel-shader-resource state; none when no shape has one).
    ///
    /// # Safety
    /// As [`Compose::draw`].
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn draw_shapes(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        resource: Option<&ID3D12Resource>,
        shapes: &[Shape],
        keep: &dyn Fn(*mut c_void),
    ) -> bool {
        let format = DXGI_FORMAT(present.format as i32);
        let Some(pipeline) = self.shapes.get(device, format) else {
            return false;
        };
        let slot = self.next % VIEWS;
        self.next = self.next.wrapping_add(1);
        let whole = Panel {
            x: 0,
            y: 0,
            width: present.width,
            height: present.height,
        };
        // SAFETY: slots of our own heaps; live objects; an open list; the back buffer is a
        // render target in that state, as the contract says; the constants are plain numbers.
        unsafe {
            let mut view = self.views.GetCPUDescriptorHandleForHeapStart();
            view.ptr += (slot * self.view_step) as usize;
            let mut seen = self.views.GetGPUDescriptorHandleForHeapStart();
            seen.ptr += u64::from(slot * self.view_step);
            let mut into = self.targets.GetCPUDescriptorHandleForHeapStart();
            into.ptr += (slot * self.target_step) as usize;
            device.CreateShaderResourceView(resource, Some(&picture_view()), view);
            device.CreateRenderTargetView(target, None, into);
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetGraphicsRootSignature(&self.shapes.root);
            list.SetPipelineState(&pipeline);
            list.SetGraphicsRootDescriptorTable(0, seen);
            list.OMSetRenderTargets(1, Some(&into), false, None);
            list.RSSetViewports(&[viewport(whole)]);
            list.RSSetScissorRects(&[scissor(whole)]);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            for shape in shapes {
                let constants = Constants {
                    shape: *shape,
                    paper_white: present.paper_white,
                    frame: [present.width as f32, present.height as f32],
                    hdr: u32::from(present.color == 1),
                };
                let first = std::ptr::from_ref(&constants).cast();
                list.SetGraphicsRoot32BitConstants(1, CONSTANTS, first, 0);
                list.DrawInstanced(4, 1, 0, 0);
            }
        }
        if let Some(resource) = resource {
            keep(resource.as_raw());
        }
        true
    }
}
