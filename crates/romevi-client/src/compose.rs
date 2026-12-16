// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages over the game: the framework draws the pages' picture into each frame the game
//! runtime presents.
//!
//! The runtime calls `romevi_present_v1` once a frame, after the game's own picture is in the
//! back buffer and before the runtime's own panels and the present, with the device, its open
//! command list, the back buffer (a render target) and how to keep something alive until that
//! list has run. Everything page-specific is here: the texture the picture goes in, the
//! pipeline that blends it over the frame (premultiplied alpha; SDR or HDR10), and when to draw.
//! The picture comes from `romevi-nui.exe` through shared memory (`crate::nui`).
//!
//! The framework's own notice (`crate::notice`, such as the reconnect countdown) is drawn here
//! too, over the pages, with the same pipeline into a panel of the frame. It needs no pages'
//! host: it shows when no page exists and when the host is down.
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Interface, PCSTR, s};

/// What the runtime hands over each frame (`romevi_present_v1`).
#[repr(C)]
pub struct Present {
    pub size: u32,
    pub version: u32,
    /// `ID3D12Device`.
    pub device: *mut c_void,
    /// `ID3D12GraphicsCommandList`, open; it runs before the frame is presented.
    pub list: *mut c_void,
    /// `ID3D12Resource`: the back buffer, in `D3D12_RESOURCE_STATE_RENDER_TARGET`; leave it so.
    pub target: *mut c_void,
    /// The back buffer's `DXGI_FORMAT`.
    pub format: u32,
    pub width: u32,
    pub height: u32,
    /// 0: SDR; 1: HDR10 (PQ, BT.2020).
    pub color: u32,
    /// SDR white on an HDR10 output, in nits.
    pub paper_white: f32,
    /// Hands `object` (a D3D12 object) to the runtime, which keeps a reference until `list`
    /// has run.
    pub keep: Option<unsafe extern "C" fn(context: *mut c_void, object: *mut c_void)>,
    pub keep_context: *mut c_void,
}

const VERSION: u32 = 1;
// The runtime's ABI: 72 bytes.
const _: () = assert!(std::mem::size_of::<Present>() == 72);

/// When the pages were last drawn (a frame count, 0: never): input goes to the pages only while
/// they are being drawn.
static DRAWN: AtomicU64 = AtomicU64::new(0);
static FRAMES: AtomicU64 = AtomicU64::new(0);

/// Whether the pages were drawn in one of the last few frames.
pub fn drawn_lately() -> bool {
    let drawn = DRAWN.load(Ordering::Acquire);
    drawn != 0 && FRAMES.load(Ordering::Acquire).saturating_sub(drawn) <= 4
}

const SHADER: &str = r#"
Texture2D<float4> picture : register(t0);
SamplerState stretch : register(s0);
cbuffer Params : register(b0) {
    float paper_white_nits;
    uint hdr;
};
struct Corner {
    float4 at : SV_Position;
    float2 uv : TEXCOORD0;
};
Corner corner(uint i : SV_VertexID) {
    Corner c;
    c.uv = float2(float(i & 1), float(i >> 1)) * 2.0;
    c.at = float4(c.uv.x * 2.0 - 1.0, 1.0 - c.uv.y * 2.0, 0.0, 1.0);
    return c;
}
float3 linear_to_pq(float3 nits) {
    float3 y = saturate(nits / 10000.0);
    float3 p = pow(y, 0.1593017578125);
    return pow((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p), 78.84375);
}
float4 texel(Corner c) : SV_Target {
    float4 col = picture.Sample(stretch, c.uv);
    if (hdr != 0u) {
        // An SDR picture over an HDR10 back buffer: un-premultiply, sRGB to PQ, premultiply.
        float alpha = saturate(col.a);
        float3 straight = col.rgb / max(alpha, 1e-4);
        float3 lin709 = pow(saturate(straight), 2.2);
        float3 lin2020 = float3(
            0.6274039 * lin709.r + 0.3292830 * lin709.g + 0.0433131 * lin709.b,
            0.0690973 * lin709.r + 0.9195404 * lin709.g + 0.0113623 * lin709.b,
            0.0163914 * lin709.r + 0.0880133 * lin709.g + 0.8955953 * lin709.b
        );
        col.rgb = linear_to_pq(lin2020 * paper_white_nits) * alpha;
        col.a = alpha;
    }
    return col;
}
"#;

/// Views of the picture and of the back buffer, in rings: a slot is used again only many
/// frames later, long after the list that used it has run (two a frame: the pages, the notice).
const VIEWS: u32 = 32;

/// Upload buffers in a ring ([`Uploads`]): a buffer is written again only this many uploads
/// later. A picture is uploaded at most once a frame, so by then the list that read it has run.
const UPLOADS: usize = 4;

/// The upload buffers of pictures of one size, used in turn instead of one made for each
/// picture (8 MB at 1080p, about 30 times a second while a page moves).
#[derive(Default)]
struct Uploads {
    /// Their size in bytes.
    size: u64,
    buffers: Vec<ID3D12Resource>,
    /// The one used next, once all [`UPLOADS`] are made.
    next: usize,
    /// How many were made, in all.
    made: u32,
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

struct Pipelines {
    root: ID3D12RootSignature,
    made: Vec<(i32, Option<ID3D12PipelineState>)>,
    vs: Vec<u8>,
    ps: Vec<u8>,
}

struct Texture {
    resource: ID3D12Resource,
    width: u32,
    height: u32,
    /// The picture it holds (its sequence in the shared memory).
    sequence: u64,
}

struct Compose {
    /// The device these were made on: another device, and they are made again.
    device: usize,
    pipelines: Pipelines,
    views: ID3D12DescriptorHeap,
    targets: ID3D12DescriptorHeap,
    view_step: u32,
    target_step: u32,
    next: u32,
    texture: Option<Texture>,
    /// The upload buffers of the pages' pictures, and of the notice's.
    uploads: Uploads,
    notice_uploads: Uploads,
    /// Whether the pages are drawn: something on them shows, or one has the focus.
    showing: bool,
    /// The notice's picture, and the words and panel it was drawn for.
    notice: Option<(Texture, [String; 2], crate::notice::Panel)>,
}

// SAFETY: D3D12 objects are free-threaded; the rest is plain data behind the mutex.
unsafe impl Send for Compose {}

static COMPOSE: Mutex<Option<Compose>> = Mutex::new(None);
/// Set once making the drawing objects failed: not tried again.
static BROKEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn compile(entry: PCSTR, target: PCSTR) -> windows::core::Result<Vec<u8>> {
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    // SAFETY: the source and names live through the call; out pointers are ours.
    unsafe {
        D3DCompile(
            SHADER.as_ptr().cast(),
            SHADER.len(),
            s!("romevi-pages"),
            None,
            None,
            entry,
            target,
            0,
            0,
            &mut code,
            Some(&mut errors),
        )?;
        let code = code.ok_or_else(windows::core::Error::empty)?;
        Ok(
            std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize())
                .to_vec(),
        )
    }
}

impl Compose {
    fn new(device: &ID3D12Device) -> windows::core::Result<Compose> {
        let range = D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND,
        };
        let parameters = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: 1,
                        pDescriptorRanges: &range,
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS {
                        ShaderRegister: 0,
                        RegisterSpace: 0,
                        Num32BitValues: 2,
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
        ];
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            ComparisonFunc: D3D12_COMPARISON_FUNC_NEVER,
            MaxLOD: f32::MAX,
            ShaderRegister: 0,
            RegisterSpace: 0,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            ..Default::default()
        };
        let description = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: parameters.len() as u32,
            pParameters: parameters.as_ptr(),
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        // SAFETY: the description points at live data; the blob's bytes are used before it
        // goes; plain object creation.
        unsafe {
            let mut blob: Option<ID3DBlob> = None;
            D3D12SerializeRootSignature(
                &description,
                D3D_ROOT_SIGNATURE_VERSION_1,
                &mut blob,
                None,
            )?;
            let blob = blob.ok_or_else(windows::core::Error::empty)?;
            let bytes = std::slice::from_raw_parts(
                blob.GetBufferPointer().cast::<u8>(),
                blob.GetBufferSize(),
            );
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes)?;
            let views: ID3D12DescriptorHeap =
                device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: VIEWS,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })?;
            let targets: ID3D12DescriptorHeap =
                device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    NumDescriptors: VIEWS,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                    NodeMask: 0,
                })?;
            Ok(Compose {
                device: device.as_raw() as usize,
                pipelines: Pipelines {
                    root,
                    made: Vec::new(),
                    vs: compile(s!("corner"), s!("vs_5_1"))?,
                    ps: compile(s!("texel"), s!("ps_5_1"))?,
                },
                view_step: device
                    .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV),
                target_step: device
                    .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV),
                views,
                targets,
                next: 0,
                texture: None,
                uploads: Uploads::default(),
                notice_uploads: Uploads::default(),
                showing: false,
                notice: None,
            })
        }
    }
}

impl Pipelines {
    /// The pipeline that blends into a target of `format`.
    fn get(&mut self, device: &ID3D12Device, format: DXGI_FORMAT) -> Option<ID3D12PipelineState> {
        if let Some((_, made)) = self.made.iter().find(|(f, _)| *f == format.0) {
            return made.clone();
        }
        let mut blend = D3D12_BLEND_DESC::default();
        blend.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D12_BLEND_ONE,
            DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D12_BLEND_OP_ADD,
            SrcBlendAlpha: D3D12_BLEND_ONE,
            DestBlendAlpha: D3D12_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D12_BLEND_OP_ADD,
            LogicOp: D3D12_LOGIC_OP_NOOP,
            RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
            ..Default::default()
        };
        let mut formats = [DXGI_FORMAT_UNKNOWN; 8];
        formats[0] = format;
        let code = |bytes: &[u8]| D3D12_SHADER_BYTECODE {
            pShaderBytecode: bytes.as_ptr().cast(),
            BytecodeLength: bytes.len(),
        };
        let description = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            // SAFETY: a borrowed pointer the description never releases.
            pRootSignature: unsafe { std::mem::transmute_copy(&self.root) },
            VS: code(&self.vs),
            PS: code(&self.ps),
            BlendState: blend,
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC {
                FillMode: D3D12_FILL_MODE_SOLID,
                CullMode: D3D12_CULL_MODE_NONE,
                DepthClipEnable: true.into(),
                ..Default::default()
            },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            RTVFormats: formats,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            ..Default::default()
        };
        // SAFETY: the description points at live data through the call.
        let made = match unsafe { device.CreateGraphicsPipelineState(&description) } {
            Ok(made) => Some(made),
            Err(error) => {
                tracing::warn!(
                    "pages (NUI): cannot draw into a {} back buffer: {error}",
                    format.0
                );
                None
            }
        };
        self.made.push((format.0, made.clone()));
        made
    }
}

fn transition(
    resource: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: a borrowed pointer; the barrier never releases it.
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

/// One frame: draw the pages over `present`'s back buffer, if there is anything to show.
/// True when something was drawn.
///
/// # Safety
/// `present` is valid for the call, as `romevi_present_v1` says.
pub unsafe fn present(present: *const Present) -> bool {
    let frame = FRAMES.fetch_add(1, Ordering::AcqRel) + 1;
    if present.is_null() || BROKEN.load(Ordering::Acquire) {
        return false;
    }
    // SAFETY: the caller's contract.
    let present = unsafe { &*present };
    if (present.size as usize) < std::mem::size_of::<Present>()
        || present.version != VERSION
        || present.device.is_null()
        || present.list.is_null()
        || present.target.is_null()
        || present.width == 0
        || present.height == 0
        || present.keep.is_none()
    {
        return false;
    }
    let Some(hand_over) = present.keep else {
        return false;
    };
    let picture = crate::nui::picture();
    let notice = crate::net::reconnect::notice(std::time::Instant::now());
    if picture.is_none() && notice.is_none() {
        return false;
    }
    // SAFETY: live COM objects the runtime lends for the call; borrowed, not released.
    let (device, list, target) = unsafe {
        (
            ID3D12Device::from_raw_borrowed(&present.device),
            ID3D12GraphicsCommandList::from_raw_borrowed(&present.list),
            ID3D12Resource::from_raw_borrowed(&present.target),
        )
    };
    let (Some(device), Some(list), Some(target)) = (device, list, target) else {
        return false;
    };
    let mut slot = COMPOSE.lock().unwrap_or_else(|e| e.into_inner());
    if slot
        .as_ref()
        .is_some_and(|c| c.device != device.as_raw() as usize)
    {
        *slot = None;
    }
    if slot.is_none() {
        match Compose::new(device) {
            Ok(made) => *slot = Some(made),
            Err(error) => {
                tracing::warn!("pages (NUI) cannot be drawn: {error}");
                BROKEN.store(true, Ordering::Release);
                return false;
            }
        }
    }
    let Some(compose) = slot.as_mut() else {
        return false;
    };
    let keep = |object: *mut c_void| {
        // SAFETY: the runtime takes its own reference to a live object of ours.
        unsafe { hand_over(present.keep_context, object) };
    };
    let mut drawn = false;
    if let Some(picture) = picture {
        let focused = crate::nui::focused();
        // SAFETY: an open list on `device`, live objects, the back buffer in the render-target
        // state the contract promises; what the list reads is kept until it has run.
        drawn = unsafe { compose.draw(device, list, target, present, (picture, focused), &keep) }
            .inspect(|drawn| {
                if *drawn {
                    DRAWN.store(frame, Ordering::Release);
                }
            })
            .unwrap_or_else(|error| {
                tracing::warn!("pages (NUI): a frame was not drawn: {error}");
                false
            });
    }
    if let Some(lines) = notice {
        // SAFETY: as above.
        drawn |= unsafe { compose.draw_notice(device, list, target, present, lines, &keep) }
            .unwrap_or_else(|error| {
                tracing::warn!("the framework's notice was not drawn: {error}");
                false
            });
    }
    drawn
}

impl Compose {
    /// Record the pages' draw into `list`: fill the texture again if the picture changed, then
    /// blend it over all of `target`. `keep` is given what the list reads that this does not
    /// hold on to itself.
    ///
    /// # Safety
    /// `list` is open on `device`, and `target` is a render target of `present`'s size and
    /// format in that state.
    unsafe fn draw(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        (picture, focused): (&romevi_nui::shm::Shared, bool),
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let peek = picture.peek();
        // While the host writes, what was decided last holds.
        if let Some(peek) = peek {
            self.showing = peek.visible || focused;
        }
        if !self.showing {
            return Ok(false);
        }
        if let Some(peek) = peek
            && self
                .texture
                .as_ref()
                .is_none_or(|t| t.sequence != peek.sequence)
        {
            // Straight from the shared memory into the upload memory; nothing when the host
            // wrote meanwhile (next frame tries again).
            // SAFETY: the caller's contract.
            unsafe {
                upload(
                    device,
                    list,
                    &mut self.texture,
                    &mut self.uploads,
                    &mut |memory, pitch| picture.read_rows(peek, memory, pitch).is_some(),
                    (peek.width, peek.height, peek.sequence),
                    keep,
                )?
            };
        }
        let Some(resource) = self.texture.as_ref().map(|t| t.resource.clone()) else {
            return Ok(false);
        };
        let whole = crate::notice::Panel {
            x: 0,
            y: 0,
            width: present.width,
            height: present.height,
        };
        // SAFETY: the caller's contract.
        unsafe { self.blit(device, list, target, present, &resource, whole, keep) }
    }

    /// Record the notice's draw into `list`: its picture drawn again if its words or the frame's
    /// size changed, then blended over its panel of `target`.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    unsafe fn draw_notice(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        lines: [String; 2],
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let panel = crate::notice::panel(present.width, present.height);
        if panel.width == 0 || panel.height == 0 {
            return Ok(false);
        }
        let current = self
            .notice
            .as_ref()
            .is_some_and(|(_, words, made)| *words == lines && *made == panel);
        if !current {
            let Some(pixels) = crate::notice::paint(&lines, panel.width, panel.height) else {
                static TOLD: std::sync::atomic::AtomicBool =
                    std::sync::atomic::AtomicBool::new(false);
                if !TOLD.swap(true, Ordering::AcqRel) {
                    tracing::warn!("the framework's notice cannot be drawn: no text from GDI");
                }
                return Ok(false);
            };
            let mut texture = self.notice.take().map(|(texture, _, _)| texture);
            // SAFETY: the caller's contract.
            let uploaded = unsafe {
                upload(
                    device,
                    list,
                    &mut texture,
                    &mut self.notice_uploads,
                    &mut |memory, pitch| copy_rows(&pixels, panel.width, memory, pitch),
                    (panel.width, panel.height, 0),
                    keep,
                )
            };
            if let Err(error) = uploaded {
                // A list still running may read it.
                if let Some(old) = texture {
                    keep(old.resource.as_raw());
                }
                return Err(error);
            }
            let Some(texture) = texture else {
                return Ok(false);
            };
            self.notice = Some((texture, lines, panel));
        }
        let Some(resource) = self.notice.as_ref().map(|(t, _, _)| t.resource.clone()) else {
            return Ok(false);
        };
        // SAFETY: the caller's contract.
        unsafe { self.blit(device, list, target, present, &resource, panel, keep) }
    }

    /// Blend `resource` (a picture in the pixel-shader-resource state) over `rect` of `target`.
    ///
    /// # Safety
    /// As [`Compose::draw`]; `rect` lies within the frame.
    #[allow(clippy::too_many_arguments)]
    unsafe fn blit(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        resource: &ID3D12Resource,
        rect: crate::notice::Panel,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let format = DXGI_FORMAT(present.format as i32);
        let Some(pipeline) = self.pipelines.get(device, format) else {
            return Ok(false);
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
            device.CreateShaderResourceView(
                resource,
                Some(&D3D12_SHADER_RESOURCE_VIEW_DESC {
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
                }),
                view_cpu,
            );
            device.CreateRenderTargetView(target, None, target_cpu);
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetGraphicsRootSignature(&self.pipelines.root);
            list.SetPipelineState(&pipeline);
            list.SetGraphicsRootDescriptorTable(0, view_gpu);
            let constants = [present.paper_white.to_bits(), u32::from(present.color == 1)];
            list.SetGraphicsRoot32BitConstants(
                1,
                constants.len() as u32,
                constants.as_ptr().cast(),
                0,
            );
            list.OMSetRenderTargets(1, Some(&target_cpu), false, None);
            list.RSSetViewports(&[D3D12_VIEWPORT {
                TopLeftX: rect.x as f32,
                TopLeftY: rect.y as f32,
                Width: rect.width as f32,
                Height: rect.height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]);
            list.RSSetScissorRects(&[RECT {
                left: rect.x as i32,
                top: rect.y as i32,
                right: (rect.x + rect.width) as i32,
                bottom: (rect.y + rect.height) as i32,
            }]);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list.DrawInstanced(3, 1, 0, 0);
        }
        keep(resource.as_raw());
        Ok(true)
    }
}

/// `pixels` (premultiplied BGRA rows, `width` wide) into `memory`, a row every `pitch` bytes.
fn copy_rows(pixels: &[u8], width: u32, memory: &mut [u8], pitch: usize) -> bool {
    let row = width as usize * 4;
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
unsafe fn upload(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    slot: &mut Option<Texture>,
    uploads: &mut Uploads,
    fill: &mut dyn FnMut(&mut [u8], usize) -> bool,
    (width, height, sequence): (u32, u32, u64),
    keep: &dyn Fn(*mut c_void),
) -> windows::core::Result<()> {
    let row = width as usize * 4;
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
        *slot = Some(Texture {
            resource: made.ok_or_else(windows::core::Error::empty)?,
            width,
            height,
            sequence: 0,
        });
    }
    let Some(texture) = slot.as_mut() else {
        return Ok(());
    };
    let from = D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: a borrowed pointer the location never releases.
        pResource: unsafe { std::mem::transmute_copy(&buffer) },
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: 0,
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    Width: width,
                    Height: height,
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

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_nui::shm::Shared;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory4};
    use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};

    unsafe extern "C" fn keep(context: *mut c_void, object: *mut c_void) {
        // SAFETY: the test's own list of objects, and a live object.
        let (kept, object) = unsafe {
            (
                &mut *context.cast::<Vec<windows::core::IUnknown>>(),
                windows::core::IUnknown::from_raw_borrowed(&object),
            )
        };
        kept.extend(object.cloned());
    }

    fn present_for(target: &ID3D12Resource, kept: &mut Vec<windows::core::IUnknown>) -> Present {
        Present {
            size: std::mem::size_of::<Present>() as u32,
            version: VERSION,
            device: std::ptr::null_mut(),
            list: std::ptr::null_mut(),
            target: target.as_raw(),
            format: DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
            width: 4,
            height: 4,
            color: 0,
            paper_white: 200.0,
            keep: Some(keep),
            keep_context: (kept as *mut Vec<windows::core::IUnknown>).cast(),
        }
    }

    #[test]
    fn a_frame_the_runtime_does_not_describe_fully_is_left_alone() {
        // SAFETY: null, and a struct of the wrong size or version: nothing is read past them.
        unsafe {
            assert!(!present(std::ptr::null()));
            let mut short = std::mem::zeroed::<Present>();
            short.size = 8;
            assert!(!present(&short));
        }
        assert!(!drawn_lately());
    }

    /// The pages' picture blended over a frame on Direct3D 12's software device (WARP), read
    /// back: premultiplied alpha over what the game drew, and nothing when nothing shows.
    #[test]
    fn the_pages_are_blended_over_the_frame() {
        // SAFETY: plain Direct3D 12 on objects of this test, waited on before reading.
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).unwrap();
            let device = device.unwrap();
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                    ..Default::default()
                })
                .unwrap();
            let allocator: ID3D12CommandAllocator = device
                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                .unwrap();
            // The game's frame: 4x4, opaque blue.
            let mut target: Option<ID3D12Resource> = None;
            let blue = D3D12_CLEAR_VALUE {
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Anonymous: D3D12_CLEAR_VALUE_0 {
                    Color: [0.0, 0.0, 1.0, 1.0],
                },
            };
            device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES {
                        Type: D3D12_HEAP_TYPE_DEFAULT,
                        ..Default::default()
                    },
                    D3D12_HEAP_FLAG_NONE,
                    &D3D12_RESOURCE_DESC {
                        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                        Width: 4,
                        Height: 4,
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                        ..Default::default()
                    },
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                    Some(&blue),
                    &mut target,
                )
                .unwrap();
            let target = target.unwrap();
            let mut readback: Option<ID3D12Resource> = None;
            device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES {
                        Type: D3D12_HEAP_TYPE_READBACK,
                        ..Default::default()
                    },
                    D3D12_HEAP_FLAG_NONE,
                    &D3D12_RESOURCE_DESC {
                        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                        Width: 4 * 256,
                        Height: 1,
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                        ..Default::default()
                    },
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    None,
                    &mut readback,
                )
                .unwrap();
            let readback = readback.unwrap();
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let event = CreateEventW(None, false, false, None).unwrap();
            let mut fenced = 0;
            let rtvs: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    NumDescriptors: 1,
                    ..Default::default()
                })
                .unwrap();
            let rtv = rtvs.GetCPUDescriptorHandleForHeapStart();
            device.CreateRenderTargetView(&target, None, rtv);

            // The pages: a 2x2 picture, red at half (premultiplied), stretched over the frame.
            // The game's memory and the host's are one: here the test writes it.
            let game = Shared::create().unwrap();
            let host = &game;
            assert!(host.write(2, 2, true, &[0, 0, 128, 128].repeat(4)));

            let mut compose = Compose::new(&device).unwrap();
            let mut frame = |compose: &mut Compose, picture: (&Shared, bool)| -> (bool, [u8; 4]) {
                allocator.Reset().unwrap();
                let list: ID3D12GraphicsCommandList = device
                    .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
                    .unwrap();
                list.ClearRenderTargetView(rtv, &[0.0, 0.0, 1.0, 1.0], None);
                let mut kept = Vec::new();
                let present = present_for(&target, &mut kept);
                let keep_one = |object: *mut c_void| keep(present.keep_context, object);
                let drawn = compose
                    .draw(&device, &list, &target, &present, picture, &keep_one)
                    .unwrap();
                list.ResourceBarrier(&[transition(
                    &target,
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                )]);
                let to = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&readback),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                        PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                            Offset: 0,
                            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                                Width: 4,
                                Height: 4,
                                Depth: 1,
                                RowPitch: 256,
                            },
                        },
                    },
                };
                let from = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&target),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                        SubresourceIndex: 0,
                    },
                };
                list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
                list.ResourceBarrier(&[transition(
                    &target,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                )]);
                list.Close().unwrap();
                queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
                fenced += 1;
                queue.Signal(&fence, fenced).unwrap();
                fence.SetEventOnCompletion(fenced, event).unwrap();
                WaitForSingleObject(event, INFINITE);
                let mut data = std::ptr::null_mut();
                readback.Map(0, None, Some(&mut data)).unwrap();
                // The middle of the frame, (2, 2).
                let mut pixel = [0u8; 4];
                std::ptr::copy_nonoverlapping(
                    data.cast::<u8>().add(2 * 256 + 2 * 4),
                    pixel.as_mut_ptr(),
                    4,
                );
                readback.Unmap(0, None);
                drop(kept);
                (drawn, pixel)
            };

            // Shown: red at half over blue, B = 255 * (1 - 128/255), R = 128.
            let (drawn, [b, g, r, a]) = frame(&mut compose, (&game, false));
            assert!(drawn);
            assert!((126..=128).contains(&b) && g == 0 && (127..=129).contains(&r) && a == 255);
            // Nothing visible and no focus: the frame is the game's alone.
            assert!(host.write(2, 2, false, &[0; 16]));
            assert_eq!(
                frame(&mut compose, (&game, false)),
                (false, [255, 0, 0, 255])
            );
            // A page with the focus is drawn even when nothing on it shows.
            assert_eq!(frame(&mut compose, (&game, true)), (true, [255, 0, 0, 255]));
            // Ten pictures in a row (green and red in turn, opaque), each shown: the upload
            // buffers are made once and used in turn.
            for picture in 0..10u8 {
                let pixel = if picture % 2 == 0 {
                    [0, 255, 0, 255]
                } else {
                    [0, 0, 255, 255]
                };
                assert!(host.write(2, 2, true, &pixel.repeat(4)));
                assert_eq!(
                    frame(&mut compose, (&game, false)),
                    (true, pixel),
                    "picture {picture}"
                );
            }
            assert!(compose.uploads.made <= UPLOADS as u32);
            assert_eq!(compose.uploads.buffers.len(), UPLOADS);
            // A new size makes a new texture.
            assert!(host.write(1, 1, true, &[0, 255, 0, 255]));
            let (drawn, pixel) = frame(&mut compose, (&game, false));
            assert!(drawn && pixel == [0, 255, 0, 255]);
            CloseHandle(event).unwrap();
        }
    }
}
