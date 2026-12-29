// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The device's side: the shader, the pipelines (SDR or HDR10), the texture the picture goes in.

use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Interface, PCSTR, s};

use super::shapes;
use super::upload::Uploads;

/// What both shaders share: the picture, its sampler, and a texel of it as the frame takes it
/// (SDR, or HDR10).
pub(super) const COLOUR: &str = r#"
Texture2D<float4> picture : register(t0);
SamplerState stretch : register(s0);
struct Corner {
    float4 at : SV_Position;
    float2 uv : TEXCOORD0;
};
float3 linear_to_pq(float3 nits) {
    float3 y = saturate(nits / 10000.0);
    float3 p = pow(y, 0.1593017578125);
    return pow((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p), 78.84375);
}
float4 to_frame(float4 col, float paper_white_nits, uint hdr) {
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
float4 shade(float2 uv, float paper_white_nits, uint hdr) {
    return to_frame(picture.Sample(stretch, uv), paper_white_nits, hdr);
}
"#;

/// The pages over the screen: one triangle that covers the frame.
const SHADER: &str = r#"
cbuffer Params : register(b0) {
    float paper_white_nits;
    uint hdr;
};
Corner corner(uint i : SV_VertexID) {
    Corner c;
    c.uv = float2(float(i & 1), float(i >> 1)) * 2.0;
    c.at = float4(c.uv.x * 2.0 - 1.0, 1.0 - c.uv.y * 2.0, 0.0, 1.0);
    return c;
}
float4 texel(Corner c) : SV_Target {
    return shade(c.uv, paper_white_nits, hdr);
}
"#;

/// Views of the picture and of the back buffer, in rings: a slot is used again only many
/// frames later, long after the list that used it has run (at most five a frame: the pages, the
/// notice, the voice's sign, the player's own overlay and its place before it).
pub(super) const VIEWS: u32 = 96;

/// A pipeline's render target formats (`D3D12_SIMULTANEOUS_RENDER_TARGET_COUNT`).
const RENDER_TARGETS: usize = 8;

pub(super) struct Pipelines {
    pub(super) root: ID3D12RootSignature,
    pub(super) made: Vec<(i32, Option<ID3D12PipelineState>)>,
    pub(super) vs: Vec<u8>,
    pub(super) ps: Vec<u8>,
}

pub(super) struct Texture {
    pub(super) resource: ID3D12Resource,
    pub(super) width: u32,
    pub(super) height: u32,
    /// The picture it holds (its sequence in the shared memory).
    pub(super) sequence: u64,
    /// When its host began that one (`romevi_nui::shm::Picture::begun`).
    pub(super) begun: u64,
}

impl Texture {
    /// What it holds is not known any more: the next picture is taken whole.
    pub(super) fn forget(&mut self) {
        self.sequence = 0;
    }
}

pub(super) struct Compose {
    /// The device these were made on. They keep it alive, so no other comes to its address.
    pub(super) device: usize,
    pub(super) pipelines: Pipelines,
    /// What draws the player's own overlay and its opening (`super::shapes`).
    pub(super) shapes: Pipelines,
    pub(super) views: ID3D12DescriptorHeap,
    pub(super) targets: ID3D12DescriptorHeap,
    pub(super) view_step: u32,
    pub(super) target_step: u32,
    pub(super) next: u32,
    pub(super) texture: Option<Texture>,
    /// The upload buffers of the pages' pictures, and of the notice's.
    pub(super) uploads: Uploads,
    pub(super) notice_uploads: Uploads,
    /// Whether the pages are drawn: something on them shows, or one has the focus.
    pub(super) showing: bool,
    /// The notice's picture, and the words and panel it was drawn for.
    pub(super) notice: Option<(
        Texture,
        crate::pages::notice::Shown,
        crate::pages::notice::Panel,
    )>,
    /// The voice's sign: its picture, and the sign and panel it was drawn for; its uploads.
    pub(super) badge: Option<(
        Texture,
        crate::pages::voice_badge::Badge,
        crate::pages::notice::Panel,
    )>,
    pub(super) badge_uploads: Uploads,
    /// The player's own overlay, and its place until its page is there.
    pub(super) overlay: super::overlay::Overlay,
    pub(super) opening: super::opening::Opening,
    /// The framework's own card.
    pub(super) card: super::card::Card,
    /// What draws the pages in the world, made the first time one shows; its error when it
    /// could not be made (not tried again).
    pub(super) quads: Option<Result<super::quads::Quads, String>>,
}

// SAFETY: D3D12 objects are free-threaded; the rest is plain data behind the mutex.
unsafe impl Send for Compose {}

/// One for each device drawn on: in a game run one, as a rule.
pub(super) static COMPOSE: Mutex<Vec<Compose>> = Mutex::new(Vec::new());

/// Set once making the drawing objects failed: not tried again.
pub(super) static BROKEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Why no frame of the game can be taken in this game run, when none can: a photo and a recording come
/// from the framework's drawing. In a safe start it is off; it also stays off once it failed.
pub(crate) fn takes_nothing() -> Option<&'static str> {
    if !crate::platform::settings::drawing_layer() {
        return Some(SAFE_START);
    }
    BROKEN
        .load(std::sync::atomic::Ordering::Acquire)
        .then_some(DRAWING_FAILED)
}

/// What a script hears for a photo or a recording of a game whose drawing is off or failed.
const SAFE_START: &str = "the player's game runs in a safe start, without ROME VI's drawing";
const DRAWING_FAILED: &str = "ROME VI's drawing failed in the player's game";

/// `entry` of `source` (after [`COLOUR`]) compiled for `target`.
pub(super) fn compile(source: &str, entry: PCSTR, target: PCSTR) -> windows::core::Result<Vec<u8>> {
    let source = [COLOUR, source].concat();
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    // SAFETY: the source and names live through the call; out pointers are ours.
    unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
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

/// The compiled shaders of what every frame may draw, each a vertex and a pixel shader.
struct Code {
    pages: [Vec<u8>; 2],
    shapes: [Vec<u8>; 2],
}

/// The shaders, compiled the first time they are asked for.
fn code() -> windows::core::Result<&'static Code> {
    static CODE: OnceLock<windows::core::Result<Code>> = OnceLock::new();
    let both = |source| -> windows::core::Result<[Vec<u8>; 2]> {
        Ok([
            compile(source, s!("corner"), s!("vs_5_1"))?,
            compile(source, s!("texel"), s!("ps_5_1"))?,
        ])
    };
    let made = CODE.get_or_init(|| {
        Ok(Code {
            pages: both(SHADER)?,
            shapes: both(shapes::SHADER)?,
        })
    });
    made.as_ref().map_err(Clone::clone)
}

/// Compile the shaders on a thread of its own, so that the first frame with something to draw does
/// not wait for them.
pub(crate) fn warm() {
    let compiled = std::thread::Builder::new()
        .name("romevi-shaders".to_owned())
        .spawn(|| drop(code()));
    if let Err(error) = compiled {
        tracing::debug!("the pages' shaders are compiled when first drawn: {error}");
    }
}

/// The pages' constants: the paper white and whether the frame is HDR10.
const PAGE_CONSTANTS: u32 = 2;

/// A root signature of a table of `views` views, the picture's first, and `constants` 32-bit
/// constants that `seen_by` sees.
pub(super) fn root_signature(
    device: &ID3D12Device,
    views: u32,
    constants: u32,
    seen_by: D3D12_SHADER_VISIBILITY,
) -> windows::core::Result<ID3D12RootSignature> {
    let range = picture_range(views);
    let parameters = root_parameters(&range, constants, seen_by);
    let sampler = picture_sampler();
    let description = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: parameters.len() as u32,
        pParameters: parameters.as_ptr(),
        NumStaticSamplers: 1,
        pStaticSamplers: &sampler,
        Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
    };
    // SAFETY: the description points at live data; the blob's bytes are used before it goes;
    // plain object creation.
    unsafe {
        let mut blob: Option<ID3DBlob> = None;
        D3D12SerializeRootSignature(&description, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
        let blob = blob.ok_or_else(windows::core::Error::empty)?;
        let bytes =
            std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        device.CreateRootSignature(0, bytes)
    }
}

impl Compose {
    pub(super) fn new(device: &ID3D12Device) -> windows::core::Result<Compose> {
        let pages = root_signature(device, 1, PAGE_CONSTANTS, D3D12_SHADER_VISIBILITY_PIXEL)?;
        let shapes = root_signature(device, 1, shapes::CONSTANTS, D3D12_SHADER_VISIBILITY_ALL)?;
        let code = code()?;
        // SAFETY: plain object creation.
        unsafe {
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
                pipelines: Pipelines::with(pages, &code.pages),
                shapes: Pipelines::with(shapes, &code.shapes),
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
                badge: None,
                badge_uploads: Uploads::default(),
                overlay: super::overlay::Overlay::default(),
                opening: super::opening::Opening::default(),
                card: super::card::Card::default(),
                quads: None,
            })
        }
    }
}

/// The root signature's views: the picture, and what a shader reads beside it.
fn picture_range(views: u32) -> D3D12_DESCRIPTOR_RANGE {
    D3D12_DESCRIPTOR_RANGE {
        RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
        NumDescriptors: views,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND,
    }
}

/// The root signature's parameters: the picture's view (`range`), and `constants` constants
/// that `seen_by` sees.
fn root_parameters(
    range: &D3D12_DESCRIPTOR_RANGE,
    constants: u32,
    seen_by: D3D12_SHADER_VISIBILITY,
) -> [D3D12_ROOT_PARAMETER; 2] {
    [
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                    NumDescriptorRanges: 1,
                    pDescriptorRanges: range,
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
                    Num32BitValues: constants,
                },
            },
            ShaderVisibility: seen_by,
        },
    ]
}

/// The picture's sampler: linear, clamped.
fn picture_sampler() -> D3D12_STATIC_SAMPLER_DESC {
    D3D12_STATIC_SAMPLER_DESC {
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
    }
}

impl Pipelines {
    fn with(root: ID3D12RootSignature, [vs, ps]: &[Vec<u8>; 2]) -> Self {
        Self {
            root,
            made: Vec::new(),
            vs: vs.clone(),
            ps: ps.clone(),
        }
    }

    /// The pipeline that blends into a target of `format`.
    pub(super) fn get(
        &mut self,
        device: &ID3D12Device,
        format: DXGI_FORMAT,
    ) -> Option<ID3D12PipelineState> {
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
        let mut formats = [DXGI_FORMAT_UNKNOWN; RENDER_TARGETS];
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

pub(crate) fn transition(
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
