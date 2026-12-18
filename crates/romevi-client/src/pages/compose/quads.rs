// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages in the world (`crate::pages::dui`): each DUI's picture in a texture of its own,
//! and its surfaces drawn into the frame as quads whose corners the camera gives, blended as the
//! pages over the screen are, before them.

use std::collections::BTreeMap;
use std::ffi::c_void;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::core::{Interface, s};

use super::Present;
use super::device::{Pipelines, Texture, compile, root_signature};
use super::draw::picture_view;
use super::upload::{Uploads, upload};
use crate::pages::dui::Drawn;

/// A surface's quad: four corners in clip space, as a strip.
const SHADER: &str = r#"
cbuffer Params : register(b0) {
    float4 corners[4];
    float paper_white_nits;
    uint hdr;
};
Corner corner(uint i : SV_VertexID) {
    Corner c;
    c.uv = float2(float(i & 1), float(i >> 1));
    c.at = corners[i];
    return c;
}
float4 texel(Corner c) : SV_Target {
    return shade(c.uv, paper_white_nits, hdr);
}
"#;

/// The constants of one quad: four corners of four numbers, the paper white, the HDR flag.
const CONSTANTS: u32 = 18;
/// A quad's corners.
const CORNERS: u32 = 4;
/// Where the paper white and the HDR flag are among the constants, after the corners.
const PAPER_WHITE_AT: usize = 16;
const HDR_AT: usize = 17;
/// Views of the DUIs' pictures in a ring: at most one a DUI a frame, so a slot is used again
/// only after many frames, long after the list that used it has run.
const PICTURE_VIEWS: u32 = 256;
/// Views of the back buffer in a ring, one a frame.
const TARGET_VIEWS: u32 = 32;

/// One DUI's texture and the upload buffers it is filled through.
#[derive(Default)]
struct Held {
    texture: Option<Texture>,
    uploads: Uploads,
}

pub(crate) struct Quads {
    pipelines: Pipelines,
    views: ID3D12DescriptorHeap,
    targets: ID3D12DescriptorHeap,
    view_step: u32,
    target_step: u32,
    next_view: u32,
    next_target: u32,
    held: BTreeMap<u32, Held>,
}

impl Quads {
    pub(super) fn new(device: &ID3D12Device) -> windows::core::Result<Self> {
        let root = root_signature(device, CONSTANTS, D3D12_SHADER_VISIBILITY_ALL)?;
        let heap = |kind, count, flags| D3D12_DESCRIPTOR_HEAP_DESC {
            Type: kind,
            NumDescriptors: count,
            Flags: flags,
            NodeMask: 0,
        };
        // SAFETY: plain object creation.
        unsafe {
            Ok(Self {
                pipelines: Pipelines {
                    root,
                    made: Vec::new(),
                    vs: compile(SHADER, s!("corner"), s!("vs_5_1"))?,
                    ps: compile(SHADER, s!("texel"), s!("ps_5_1"))?,
                },
                views: device.CreateDescriptorHeap(&heap(
                    D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    PICTURE_VIEWS,
                    D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                ))?,
                targets: device.CreateDescriptorHeap(&heap(
                    D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    TARGET_VIEWS,
                    D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                ))?,
                view_step: device
                    .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV),
                target_step: device
                    .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV),
                next_view: 0,
                next_target: 0,
                held: BTreeMap::new(),
            })
        }
    }

    /// Record the DUIs' draws into `list`: each picture uploaded again when it changed, then its
    /// surfaces blended over `target`. True when a surface was drawn.
    ///
    /// # Safety
    /// As `Compose::draw`.
    pub(super) unsafe fn draw(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        duis: &[Drawn],
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        // The textures of DUIs gone; a list still running may read them.
        let live: Vec<u32> = duis.iter().map(|dui| dui.id).collect();
        let gone: Vec<u32> = self
            .held
            .keys()
            .filter(|id| !live.contains(id))
            .copied()
            .collect();
        for id in gone {
            if let Some(texture) = self.held.remove(&id).and_then(|held| held.texture) {
                keep(texture.resource.as_raw());
            }
        }
        let format = DXGI_FORMAT(present.format as i32);
        let Some(pipeline) = self.pipelines.get(device, format) else {
            return Ok(false);
        };
        let mut target_view = None;
        let mut drawn = false;
        for dui in duis.iter().filter(|dui| !dui.quads.is_empty()) {
            // SAFETY: the caller's contract.
            let Some(resource) = (unsafe { self.picture(device, list, dui, keep)? }) else {
                continue;
            };
            let target_cpu = match target_view {
                Some(view) => view,
                None => {
                    // SAFETY: a slot of our own heap; the back buffer is live.
                    let view = unsafe { self.target_view(device, target) };
                    target_view = Some(view);
                    view
                }
            };
            // SAFETY: as above, and `pipeline` is one of ours for the target's format.
            unsafe {
                self.record(
                    device,
                    list,
                    (&pipeline, target_cpu),
                    present,
                    &resource,
                    dui,
                );
            }
            keep(resource.as_raw());
            drawn = true;
        }
        Ok(drawn)
    }

    /// DUI `dui`'s texture, filled again when its host wrote a new picture; none before its
    /// first.
    ///
    /// # Safety
    /// As `Compose::draw`.
    unsafe fn picture(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        dui: &Drawn,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<Option<ID3D12Resource>> {
        let held = self.held.entry(dui.id).or_default();
        let memory = &dui.memory.0;
        if let Some(peek) = memory.peek()
            && held
                .texture
                .as_ref()
                .is_none_or(|texture| texture.sequence != peek.sequence)
        {
            // SAFETY: the caller's contract; one upload a frame through this DUI's buffers.
            unsafe {
                upload(
                    device,
                    list,
                    &mut held.texture,
                    &mut held.uploads,
                    &mut |rows, pitch| memory.read_rows(peek, rows, pitch).is_some(),
                    (peek.width, peek.height, peek.sequence),
                    keep,
                )?;
            }
        }
        Ok(held
            .texture
            .as_ref()
            .map(|texture| texture.resource.clone()))
    }

    /// A view of `target` in the next slot of the ring.
    ///
    /// # Safety
    /// `target` is a live render target on `device`.
    unsafe fn target_view(
        &mut self,
        device: &ID3D12Device,
        target: &ID3D12Resource,
    ) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        let slot = self.next_target % TARGET_VIEWS;
        self.next_target = self.next_target.wrapping_add(1);
        // SAFETY: a slot of our own heap; the caller's contract for `target`.
        unsafe {
            let view = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: self.targets.GetCPUDescriptorHandleForHeapStart().ptr
                    + (slot * self.target_step) as usize,
            };
            device.CreateRenderTargetView(target, None, view);
            view
        }
    }

    /// Record `dui`'s surfaces: its picture's view, then a strip of four corners for each.
    ///
    /// # Safety
    /// As `Compose::draw`; `target` is a view of the back buffer.
    unsafe fn record(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        (pipeline, target): (&ID3D12PipelineState, D3D12_CPU_DESCRIPTOR_HANDLE),
        present: &Present,
        resource: &ID3D12Resource,
        dui: &Drawn,
    ) {
        let slot = self.next_view % PICTURE_VIEWS;
        self.next_view = self.next_view.wrapping_add(1);
        let whole = RECT {
            left: 0,
            top: 0,
            right: present.width as i32,
            bottom: present.height as i32,
        };
        // SAFETY: slots of our own heaps; live objects; an open list.
        unsafe {
            let view_cpu = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: self.views.GetCPUDescriptorHandleForHeapStart().ptr
                    + (slot * self.view_step) as usize,
            };
            let view_gpu = D3D12_GPU_DESCRIPTOR_HANDLE {
                ptr: self.views.GetGPUDescriptorHandleForHeapStart().ptr
                    + u64::from(slot * self.view_step),
            };
            device.CreateShaderResourceView(resource, Some(&picture_view()), view_cpu);
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetGraphicsRootSignature(&self.pipelines.root);
            list.SetPipelineState(pipeline);
            list.SetGraphicsRootDescriptorTable(0, view_gpu);
            list.OMSetRenderTargets(1, Some(&target), false, None);
            list.RSSetViewports(&[D3D12_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: present.width as f32,
                Height: present.height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]);
            list.RSSetScissorRects(&[whole]);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            for corners in &dui.quads {
                let constants = constants(corners, present);
                list.SetGraphicsRoot32BitConstants(1, CONSTANTS, constants.as_ptr().cast(), 0);
                list.DrawInstanced(CORNERS, 1, 0, 0);
            }
        }
    }
}

/// A quad's constants: its corners, then the frame's paper white and HDR flag.
fn constants(corners: &[[f32; 4]; 4], present: &Present) -> [u32; CONSTANTS as usize] {
    let mut constants = [0u32; CONSTANTS as usize];
    for (to, value) in constants.iter_mut().zip(corners.iter().flatten()) {
        *to = value.to_bits();
    }
    constants[PAPER_WHITE_AT] = present.paper_white.to_bits();
    constants[HDR_AT] = u32::from(present.color == 1);
    constants
}
