// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages in the world (`crate::pages::dui`): each DUI's picture in a texture of its own,
//! and its surfaces drawn as quads whose corners the camera gives, blended as the pages over the
//! screen are: into the game's own picture ([`super::scene`]), or into the frame before them. Where the game drew something nearer to the camera
//! ([`super::depth`]), that stays in front.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::{Arc, Weak};

use romevi_game::viewport::Eye;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_R32_FLOAT};
use windows::core::{Interface, s};

use super::Present;
use super::blit::picture_view;
use super::depth::WorldDepth;
use super::device::{Pipelines, Texture, compile, root_signature, transition};
use super::upload::{Uploads, take};
use crate::pages::dui::{Drawn, Memory};

/// A surface's quad: four corners in clip space, as a strip; each pixel as much as the world in
/// front of it leaves to see.
///
/// The game's depth is reversed: 1 at the near distance, 0 at the far one. It is drawn at the
/// size before the upscaler, moved by a part of a pixel each frame (`jitter`), so four of its
/// texels are compared and their answers blended: an edge is soft and does not tremble.
const SHADER: &str = r#"
Texture2D<float> world : register(t1);
static const int MOST_LOOKS = 4;
cbuffer Params : register(b0) {
    float4 corners[4];
    float paper_white_nits;
    uint hdr;
    float2 frame;
    float2 jitter;
    float near_plane;
    float far_plane;
    float2 drawn;
    uint behind;
};
struct Placed {
    float4 at : SV_Position;
    float2 uv : TEXCOORD0;
    float ahead : TEXCOORD1;
};
Placed corner(uint i : SV_VertexID) {
    Placed c;
    c.uv = float2(float(i & 1), float(i >> 1));
    c.at = corners[i];
    c.ahead = corners[i].w;
    return c;
}
float open(int2 texel, float ahead) {
    int2 inside = clamp(texel, int2(0, 0), int2(drawn) - 1);
    float stored = world.Load(int3(inside, 0));
    float there = near_plane * far_plane / (stored * (far_plane - near_plane) + near_plane);
    return ahead <= there ? 1.0 : 0.0;
}
float seen(float2 at, float ahead) {
    float2 texel = (at / frame + jitter) * drawn - 0.5;
    int2 first = int2(floor(texel));
    float2 part = texel - floor(texel);
    float above = lerp(open(first, ahead), open(first + int2(1, 0), ahead), part.x);
    float below = lerp(open(first + int2(0, 1), ahead), open(first + int2(1, 1), ahead), part.x);
    return lerp(above, below, part.y);
}
// The page at `uv`: where a pixel covers several of its texels (far away, or from the side), the
// mean of up to four by four of them, so that writing stays readable and does not flicker.
float4 look(float2 uv) {
    float2 size;
    picture.GetDimensions(size.x, size.y);
    float2 across = ddx(uv);
    float2 down = ddy(uv);
    int columns = clamp(int(ceil(length(across * size))), 1, MOST_LOOKS);
    int rows = clamp(int(ceil(length(down * size))), 1, MOST_LOOKS);
    float4 sum = 0.0;
    for (int row = 0; row < rows; row++) {
        for (int column = 0; column < columns; column++) {
            float2 part = (float2(column, row) + 0.5) / float2(columns, rows) - 0.5;
            sum += picture.SampleLevel(stretch, uv + across * part.x + down * part.y, 0.0);
        }
    }
    return sum / (rows * columns);
}
float4 texel(Placed c) : SV_Target {
    float slope = fwidth(c.ahead);
    float4 colour = to_frame(look(c.uv), paper_white_nits, hdr);
    if (behind != 0u) {
        float slack = SLACK_METRES + c.ahead * SLACK_SHARE + slope;
        colour *= seen(c.at.xy, c.ahead - slack);
    }
    return colour;
}
"#;

/// How much nearer than a page something must be to hide it, in metres and as a share of the
/// page's distance: a page right on a wall is not lost in it.
const SLACK: [(&str, &str); 2] = [("SLACK_METRES", "0.02"), ("SLACK_SHARE", "0.002")];

/// The constants of one quad: four corners of four numbers, the paper white, the HDR flag, and
/// what the game's depth is read with.
const CONSTANTS: u32 = 27;
/// A quad's corners.
const CORNERS: u32 = 4;
/// Where the paper white and the HDR flag are among the constants, after the corners, and the
/// first of the depth's.
const PAPER_WHITE_AT: usize = 16;
const HDR_AT: usize = 17;
const DEPTH_AT: usize = 18;
/// The views a draw reads: the DUI's picture, and the game's depth.
const VIEWS_EACH: u32 = 2;
/// Views of the DUIs' pictures (each with one of the depth) in a ring: at most one a DUI a frame,
/// so a slot is used again only after many frames, long after the list that used it has run.
const PICTURE_VIEWS: u32 = 256;
/// Views of the back buffer in a ring, one a frame.
const TARGET_VIEWS: u32 = 32;

/// The states the depth's copy rests in and is read in.
const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COMMON;
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;

/// One DUI's texture and the upload buffers it is filled through.
#[derive(Default)]
struct Held {
    texture: Option<Texture>,
    uploads: Uploads,
    /// The memory the texture's picture is from. A DUI made again under its number has other
    /// memory, whose pictures are numbered from the start again; held weakly, so its address is
    /// not another's while this is kept.
    source: Weak<Memory>,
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
        let root = root_signature(device, VIEWS_EACH, CONSTANTS, D3D12_SHADER_VISIBILITY_ALL)?;
        let source = SLACK
            .iter()
            .fold(SHADER.to_owned(), |source, (name, value)| {
                source.replace(name, value)
            });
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
                    vs: compile(&source, s!("corner"), s!("vs_5_1"))?,
                    ps: compile(&source, s!("texel"), s!("ps_5_1"))?,
                },
                views: device.CreateDescriptorHeap(&heap(
                    D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    PICTURE_VIEWS * VIEWS_EACH,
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
    /// surfaces blended over `target`, behind what `world` says is nearer. True when a surface was
    /// drawn.
    ///
    /// # Safety
    /// As `Compose::draw`.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn draw(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        duis: &[Drawn],
        world: Option<&WorldDepth>,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        self.forget_gone(duis, keep);
        let format = DXGI_FORMAT(present.format as i32);
        let Some(pipeline) = self.pipelines.get(device, format) else {
            return Ok(false);
        };
        let shows = duis.iter().any(|dui| !dui.quads.is_empty());
        let world = world.filter(|_| shows);
        let turn = |before, after| {
            if let Some(world) = world {
                // SAFETY: an open list; the depth's copy rests in the common state.
                unsafe { list.ResourceBarrier(&[transition(&world.texture, before, after)]) };
            }
        };
        if let Some(world) = world {
            keep(world.texture.as_raw());
        }
        turn(REST, READ);
        let mut target_view = None;
        let mut drawn = Ok(false);
        for dui in duis.iter().filter(|dui| !dui.quads.is_empty()) {
            // SAFETY: the caller's contract.
            let resource = match unsafe { self.picture(device, list, dui, keep) } {
                Ok(Some(resource)) => resource,
                Ok(None) => continue,
                Err(error) => {
                    drawn = Err(error);
                    break;
                }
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
                    (&resource, world),
                    dui,
                );
            }
            keep(resource.as_raw());
            drawn = Ok(true);
        }
        turn(READ, REST);
        drawn
    }

    /// Let go of the textures of DUIs that are not in `duis` any more.
    pub(super) fn forget_gone(&mut self, duis: &[Drawn], keep: &dyn Fn(*mut c_void)) {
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
        let same = std::ptr::eq(held.source.as_ptr(), Arc::as_ptr(&dui.memory));
        if !same {
            // Its picture is of other memory: nothing of it counts as this one's.
            held.texture.iter_mut().for_each(Texture::forget);
        }
        if let Some(peek) = memory.peek()
            && held
                .texture
                .as_ref()
                .is_none_or(|texture| texture.sequence != peek.sequence)
        {
            // SAFETY: the caller's contract; one upload a frame through this DUI's buffers.
            let taken = unsafe {
                take(
                    device,
                    list,
                    &mut held.texture,
                    &mut held.uploads,
                    memory,
                    (peek, same),
                    keep,
                )
            }?;
            // Not when the host wrote meanwhile: the next frame tries again.
            if taken {
                held.source = Arc::downgrade(&dui.memory);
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
        (resource, world): (&ID3D12Resource, Option<&WorldDepth>),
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
            let first = slot * VIEWS_EACH * self.view_step;
            let view_cpu = |view: u32| D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: self.views.GetCPUDescriptorHandleForHeapStart().ptr
                    + (first + view * self.view_step) as usize,
            };
            let view_gpu = D3D12_GPU_DESCRIPTOR_HANDLE {
                ptr: self.views.GetGPUDescriptorHandleForHeapStart().ptr + u64::from(first),
            };
            device.CreateShaderResourceView(resource, Some(&picture_view()), view_cpu(0));
            // With no depth, a view of nothing: the shader does not read it then.
            let mut depth = picture_view();
            depth.Format = world.map_or(DXGI_FORMAT_R32_FLOAT, |world| world.format);
            device.CreateShaderResourceView(
                world.map(|world| &world.texture),
                Some(&depth),
                view_cpu(1),
            );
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
                let constants = constants(corners, present, world);
                list.SetGraphicsRoot32BitConstants(1, CONSTANTS, constants.as_ptr().cast(), 0);
                list.DrawInstanced(CORNERS, 1, 0, 0);
            }
        }
    }
}

/// A quad's constants: its corners, the frame's paper white and HDR flag, and how the game's
/// depth is read.
fn constants(
    corners: &[[f32; 4]; 4],
    present: &Present,
    world: Option<&WorldDepth>,
) -> [u32; CONSTANTS as usize] {
    let mut constants = [0u32; CONSTANTS as usize];
    for (to, value) in constants.iter_mut().zip(corners.iter().flatten()) {
        *to = value.to_bits();
    }
    constants[PAPER_WHITE_AT] = present.paper_white.to_bits();
    constants[HDR_AT] = u32::from(present.color == 1);
    if let Some(world) = world {
        constants[DEPTH_AT..].copy_from_slice(&depth_constants(&world.eye, present));
    }
    constants
}

/// How a pixel of the frame finds its place in the game's depth, and what is there in metres.
fn depth_constants(eye: &Eye, present: &Present) -> [u32; CONSTANTS as usize - DEPTH_AT] {
    // From halves of the picture, right and up, to shares of it, right and down.
    let [right, up] = eye.jitter;
    let [width, height] = eye.size.map(|side| side as f32);
    [
        (present.width as f32).to_bits(),
        (present.height as f32).to_bits(),
        (right / 2.0).to_bits(),
        (-up / 2.0).to_bits(),
        eye.near.to_bits(),
        eye.far.to_bits(),
        width.to_bits(),
        height.to_bits(),
        1,
    ]
}

#[cfg(test)]
#[path = "quads_tests.rs"]
mod tests;
