// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One picture drawn over a part of a target.

use std::ffi::c_void;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::Present;
use super::device::{Compose, VIEWS};

/// A picture is drawn as one triangle that covers its place.
const TRIANGLE_VERTICES: u32 = 3;

impl Compose {
    /// Blend `resource` (a picture in the pixel-shader-resource state) over `rect` of `target`.
    ///
    /// # Safety
    /// As [`Compose::draw`]; `rect` lies within the frame.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn blit(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        resource: &ID3D12Resource,
        rect: crate::pages::notice::Panel,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let through = (viewport(rect), scissor(rect));
        // SAFETY: the caller's contract.
        unsafe { self.blit_through(device, list, target, present, resource, through, keep) }
    }

    /// Blend `resource` (a picture in the pixel-shader-resource state) over a viewport of
    /// `target`, as much of it as the scissor lets through.
    ///
    /// # Safety
    /// As [`Compose::draw`]; the scissor lies within the frame.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn blit_through(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        resource: &ID3D12Resource,
        (viewport, scissor): (D3D12_VIEWPORT, RECT),
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let views = Views {
            source: picture_view(),
            target: None,
            format: DXGI_FORMAT(present.format as i32),
            clears: false,
        };
        let colour = [present.paper_white.to_bits(), u32::from(present.color == 1)];
        let through = (viewport, scissor);
        // SAFETY: the caller's contract.
        Ok(unsafe {
            self.record(
                device,
                list,
                target,
                Some(resource),
                (&views, colour),
                through,
                keep,
            )
        })
    }

    /// Record a draw of `resource` over a viewport of `target`, as `views` says, with the shader's
    /// constants. Without a resource the target is only cleared.
    ///
    /// # Safety
    /// `list` is open on `device`; `target` is a render target in that state, `resource` is
    /// readable by pixel shaders, and `views` describe them.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn record(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        resource: Option<&ID3D12Resource>,
        (views, constants): (&Views, [u32; 2]),
        (viewport, scissor): (D3D12_VIEWPORT, RECT),
        keep: &dyn Fn(*mut c_void),
    ) -> bool {
        let Some(pipeline) = self.pipelines.get(device, views.format) else {
            return false;
        };
        let slot = self.next % VIEWS;
        self.next = self.next.wrapping_add(1);
        // SAFETY: slots of our own heaps; live objects; an open list; the back buffer is a
        // render target in that state, as the contract says.
        unsafe {
            let view_cpu = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: self.views.GetCPUDescriptorHandleForHeapStart().ptr
                    + (slot * self.view_step) as usize,
            };
            let view_gpu = D3D12_GPU_DESCRIPTOR_HANDLE {
                ptr: self.views.GetGPUDescriptorHandleForHeapStart().ptr
                    + u64::from(slot * self.view_step),
            };
            let target_cpu = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: self.targets.GetCPUDescriptorHandleForHeapStart().ptr
                    + (slot * self.target_step) as usize,
            };
            let target_view = views.target.as_ref().map(std::ptr::from_ref);
            device.CreateRenderTargetView(target, target_view, target_cpu);
            if views.clears {
                list.ClearRenderTargetView(target_cpu, &[0.0; 4], None);
            }
            let Some(resource) = resource else {
                return true;
            };
            device.CreateShaderResourceView(resource, Some(&views.source), view_cpu);
            keep(resource.as_raw());
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetGraphicsRootSignature(&self.pipelines.root);
            list.SetPipelineState(&pipeline);
            list.SetGraphicsRootDescriptorTable(0, view_gpu);
            list.SetGraphicsRoot32BitConstants(
                1,
                constants.len() as u32,
                constants.as_ptr().cast(),
                0,
            );
            list.OMSetRenderTargets(1, Some(&target_cpu), false, None);
            list.RSSetViewports(&[viewport]);
            list.RSSetScissorRects(&[scissor]);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list.DrawInstanced(TRIANGLE_VERTICES, 1, 0, 0);
        }
        true
    }
}

/// How [`Compose::record`] reads the picture and writes the target.
pub(super) struct Views {
    pub(super) source: D3D12_SHADER_RESOURCE_VIEW_DESC,
    /// None: the target's own.
    pub(super) target: Option<D3D12_RENDER_TARGET_VIEW_DESC>,
    /// The format the target is written in.
    pub(super) format: DXGI_FORMAT,
    /// The target is cleared first.
    pub(super) clears: bool,
}

/// A view of a picture: one level, BGRA.
pub(super) fn picture_view() -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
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

/// The viewport over `rect`.
pub(super) fn viewport(rect: crate::pages::notice::Panel) -> D3D12_VIEWPORT {
    D3D12_VIEWPORT {
        TopLeftX: rect.x as f32,
        TopLeftY: rect.y as f32,
        Width: rect.width as f32,
        Height: rect.height as f32,
        MinDepth: 0.0,
        MaxDepth: 1.0,
    }
}

/// The scissor rectangle of `rect`.
pub(super) fn scissor(rect: crate::pages::notice::Panel) -> RECT {
    RECT {
        left: rect.x as i32,
        top: rect.y as i32,
        right: (rect.x + rect.width) as i32,
        bottom: (rect.y + rect.height) as i32,
    }
}
