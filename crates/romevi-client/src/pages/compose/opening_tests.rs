// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The overlay's place until its page is there, on Direct3D 12's software device (WARP): what covers
//! the game and what does not, the page fading in over it, the same colours in HDR, and, when asked
//! for, pictures of every state to look at.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::Arc;
use std::time::{Duration, Instant};

use romevi_nui::shm::Shared;
use romevi_nui::social::{PICTURE_COMPACT, PICTURE_OPEN};
use windows::Win32::Foundation::{CloseHandle, HANDLE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory4};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::{IUnknown, Interface};

use super::device::{Compose, transition};
use super::draw::Content;
use super::overlay_tests::{one_software_device, resource};
use super::tests::{keep, present_for};
use crate::pages::dui::Memory;
use crate::pages::opening::{buttons, set_words};
use crate::pages::social::{Opening, Shown, State, Why};

const HD: (u32, u32) = (1920, 1080);
const UHD: (u32, u32) = (3840, 2160);
/// SDR white on the HDR frames, in nits.
const PAPER_WHITE: f32 = 200.0;
/// `--color-page`, `--color-accent`, as red, green, blue.
const PAGE: [u8; 3] = [0x0b, 0x09, 0x10];
const ACCENT: [u8; 3] = [0xe0, 0x33, 0x8a];

/// A software device with one frame of a game, a coast at dusk.
struct Stage {
    size: (u32, u32),
    hdr: bool,
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    allocator: ID3D12CommandAllocator,
    target: ID3D12Resource,
    views: ID3D12DescriptorHeap,
    readback: ID3D12Resource,
    fence: ID3D12Fence,
    event: HANDLE,
    fenced: u64,
    /// How long recording the last frame took.
    took: Duration,
}

/// A frame read back: its pixels as red, green, blue, in SDR.
struct Frame {
    width: usize,
    pixels: Vec<[u8; 3]>,
}

impl Frame {
    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        self.pixels[y as usize * self.width + x as usize]
    }
}

impl Stage {
    fn new(size: (u32, u32), hdr: bool) -> Self {
        let format = if hdr {
            DXGI_FORMAT_R10G10B10A2_UNORM
        } else {
            DXGI_FORMAT_B8G8R8A8_UNORM
        };
        let texture = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(size.0),
            Height: size.1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        };
        let rows = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: u64::from(pitch(size.0) * size.1),
            Height: 1,
            Format: DXGI_FORMAT_UNKNOWN,
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_NONE,
            ..texture
        };
        // SAFETY: plain creation of objects of this test's own.
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).unwrap();
            let device = device.unwrap();
            let drawn_into = D3D12_RESOURCE_STATE_RENDER_TARGET;
            let target = resource(&device, D3D12_HEAP_TYPE_DEFAULT, &texture, drawn_into);
            let copied_into = D3D12_RESOURCE_STATE_COPY_DEST;
            let readback = resource(&device, D3D12_HEAP_TYPE_READBACK, &rows, copied_into);
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    NumDescriptors: 1,
                    ..Default::default()
                })
                .unwrap();
            let view = views.GetCPUDescriptorHandleForHeapStart();
            device.CreateRenderTargetView(&target, None, view);
            Self {
                size,
                hdr,
                queue: device
                    .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                        Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                        ..Default::default()
                    })
                    .unwrap(),
                allocator: device
                    .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                    .unwrap(),
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap(),
                event: CreateEventW(None, false, false, None).unwrap(),
                fenced: 0,
                took: Duration::ZERO,
                target,
                views,
                readback,
                device,
            }
        }
    }

    /// A frame with `opening` at `now`, once its words are painted.
    fn settled(&mut self, compose: &mut Compose, opening: &Opening, now: Instant) -> Frame {
        while !compose.opening.written(opening, self.size) {
            self.frame(compose, Some(opening.clone()), None, now);
            std::thread::yield_now();
        }
        self.frame(compose, Some(opening.clone()), None, now)
    }

    /// The game's frame with `opening` and the page over it at `now`.
    fn frame(
        &mut self,
        compose: &mut Compose,
        opening: Option<Opening>,
        overlay: Option<Shown>,
        now: Instant,
    ) -> Frame {
        // SAFETY: objects of this test's own; the list has run before anything is read, and what
        // it reads is kept until then.
        unsafe {
            self.allocator.Reset().unwrap();
            let list: ID3D12GraphicsCommandList = self
                .device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &self.allocator, None)
                .unwrap();
            self.game(&list);
            let mut kept: Vec<IUnknown> = Vec::new();
            let mut present = present_for(&self.target, &mut kept);
            (present.width, present.height) = self.size;
            if self.hdr {
                present.format = DXGI_FORMAT_R10G10B10A2_UNORM.0 as u32;
                (present.color, present.paper_white) = (1, PAPER_WHITE);
            }
            let content = Content {
                opening,
                overlay,
                now: Some(now),
                ..Content::default()
            };
            let hand_over = |object: *mut c_void| keep(present.keep_context, object);
            let began = Instant::now();
            let (device, target) = (&self.device, &self.target);
            compose.draw_all(device, &list, target, &present, 0, content, &hand_over);
            self.took = began.elapsed();
            self.copy_out(&list);
            list.Close().unwrap();
            self.queue
                .ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            self.fenced += 1;
            self.queue.Signal(&self.fence, self.fenced).unwrap();
            self.fence
                .SetEventOnCompletion(self.fenced, self.event)
                .unwrap();
            WaitForSingleObject(self.event, INFINITE);
            self.read()
        }
    }

    /// What the game drew: a dusk sky over a dark sea, in bands.
    ///
    /// # Safety
    /// `list` is open.
    unsafe fn game(&self, list: &ID3D12GraphicsCommandList) {
        const BANDS: u32 = 120;
        const SKY: ([f32; 3], [f32; 3]) = ([0.16, 0.20, 0.42], [0.96, 0.55, 0.42]);
        const SEA: ([f32; 3], [f32; 3]) = ([0.42, 0.27, 0.33], [0.05, 0.08, 0.13]);
        const HORIZON: f32 = 0.62;
        // SAFETY: a live view of the test's own frame.
        unsafe {
            let view = self.views.GetCPUDescriptorHandleForHeapStart();
            for band in 0..BANDS {
                let down = band as f32 / BANDS as f32;
                let ((from, to), share) = if down < HORIZON {
                    (SKY, down / HORIZON)
                } else {
                    (SEA, (down - HORIZON) / (1.0 - HORIZON))
                };
                let mut colour = [0.0, 0.0, 0.0, 1.0];
                for channel in 0..3 {
                    colour[channel] = from[channel] + (to[channel] - from[channel]) * share;
                }
                if self.hdr {
                    colour = pq_of(colour);
                }
                let edge = |band: u32| (self.size.1 * band / BANDS) as i32;
                let rows = RECT {
                    left: 0,
                    top: edge(band),
                    right: self.size.0 as i32,
                    bottom: edge(band + 1),
                };
                list.ClearRenderTargetView(view, &colour, Some(&[rows]));
            }
        }
    }

    /// The frame copied into the buffer the processor reads.
    ///
    /// # Safety
    /// `list` is open.
    unsafe fn copy_out(&self, list: &ID3D12GraphicsCommandList) {
        // SAFETY: borrowed pointers the locations never release; an open list.
        unsafe {
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&self.readback),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: self.target.GetDesc().Format,
                            Width: self.size.0,
                            Height: self.size.1,
                            Depth: 1,
                            RowPitch: pitch(self.size.0),
                        },
                    },
                },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&self.target),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    SubresourceIndex: 0,
                },
            };
            let states = (
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            );
            list.ResourceBarrier(&[transition(&self.target, states.0, states.1)]);
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            list.ResourceBarrier(&[transition(&self.target, states.1, states.0)]);
        }
    }

    /// The frame copied out by the last list, which has run.
    fn read(&self) -> Frame {
        let (width, height) = (self.size.0 as usize, self.size.1 as usize);
        let row = pitch(self.size.0) as usize / 4;
        // SAFETY: the buffer holds `height` rows of `row` pixels of 4 bytes, mapped while it is read.
        let pixels = unsafe {
            let mut data = std::ptr::null_mut();
            self.readback.Map(0, None, Some(&mut data)).unwrap();
            let all = std::slice::from_raw_parts(data.cast::<u32>(), row * height);
            let pixels = all
                .chunks_exact(row)
                .flat_map(|line| &line[..width])
                .map(|pixel| {
                    if self.hdr {
                        sdr_of(*pixel)
                    } else {
                        rgb_of(*pixel)
                    }
                })
                .collect();
            self.readback.Unmap(0, None);
            pixels
        };
        Frame { width, pixels }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // SAFETY: the event is ours and not used again.
        unsafe { CloseHandle(self.event).unwrap() };
    }
}

/// The bytes from row to row of a frame read back.
fn pitch(width: u32) -> u32 {
    (width * 4).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT)
}

fn rgb_of(bgra: u32) -> [u8; 3] {
    let [blue, green, red, _] = bgra.to_le_bytes();
    [red, green, blue]
}

/// The constants of the PQ curve (SMPTE ST 2084).
const M1: f32 = 0.159_301_76;
const M2: f32 = 78.84375;
const C1: f32 = 0.8359375;
const C2: f32 = 18.851_562;
const C3: f32 = 18.6875;
const BRIGHTEST: f32 = 10_000.0;

/// A gray-ish colour of the game's in PQ: only for something behind the overlay.
fn pq_of(colour: [f32; 4]) -> [f32; 4] {
    colour.map(|channel| {
        if channel == 1.0 {
            return 1.0;
        }
        let y = (channel.powf(2.2) * PAPER_WHITE / BRIGHTEST).powf(M1);
        ((C1 + C2 * y) / (1.0 + C3 * y)).powf(M2)
    })
}

/// An HDR10 pixel as the SDR colour it shows at the paper white.
fn sdr_of(pixel: u32) -> [u8; 3] {
    let [red, green, blue] = [0, 10, 20].map(|shift| {
        let coded = ((pixel >> shift) & 0x3ff) as f32 / 1023.0;
        let p = coded.powf(1.0 / M2);
        ((p - C1).max(0.0) / (C2 - C3 * p)).powf(1.0 / M1) * BRIGHTEST / PAPER_WHITE
    });
    // BT.2020 to BT.709.
    let linear = [
        1.6605 * red - 0.5876 * green - 0.0728 * blue,
        -0.1246 * red + 1.1329 * green - 0.0083 * blue,
        -0.0182 * red - 0.1006 * green + 1.1187 * blue,
    ];
    linear.map(|channel| (channel.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8)
}

fn opening(state: State, compact: bool) -> Opening {
    Opening {
        share: 1.0,
        since: Instant::now(),
        state,
        page: 0.0,
        compact,
        still: false,
        chosen: 0,
        key_name: "Home".to_owned(),
    }
}

/// The page's picture, all of one colour (blue, green, red, opaque), `over` there.
fn page(of: u32, size: (u32, u32), pixel: [u8; 4], over: f32) -> Shown {
    let picture = Shared::create_sized(size.0, size.1).unwrap();
    picture.set_state(of);
    let pixels = pixel.repeat((size.0 * size.1) as usize);
    assert!(picture.write(size.0, size.1, true, &pixels));
    Shown {
        picture: Arc::new(Memory(picture)),
        of,
        fresh: true,
        share: 1.0,
        over,
        still: false,
    }
}

fn near(one: [u8; 3], other: [u8; 3], by: u8) -> bool {
    one.iter()
        .zip(other)
        .all(|(one, other)| one.abs_diff(other) <= by)
}

#[test]
fn the_compact_one_leaves_the_game_clear_around_it() {
    let _one = one_software_device();
    let mut stage = Stage::new(HD, false);
    let mut compose = Compose::new(&stage.device).unwrap();
    let now = Instant::now();
    let game = stage.frame(&mut compose, None, None, now);
    let compact = Some(opening(State::Page, true));
    let frame = stage.frame(&mut compose, compact, None, now);
    // 880 x 640 in the middle of the top edge.
    assert_eq!(frame.at(700, 300), PAGE);
    for (x, y) in [(519, 300), (1400, 300), (960, 640), (521, 638), (1398, 638)] {
        assert_eq!(frame.at(x, y), game.at(x, y), "{x}, {y}");
    }
    // Its thin edge.
    assert_eq!(frame.at(520, 300), frame.at(960, 639));
    assert_ne!(frame.at(520, 300), PAGE);
}

#[test]
fn the_page_fades_in_over_it() {
    let _one = one_software_device();
    let mut stage = Stage::new(HD, false);
    let mut compose = Compose::new(&stage.device).unwrap();
    let now = Instant::now();
    let green = |over| Some(page(PICTURE_OPEN, HD, [0, 255, 0, 255], over));
    let under = || Some(opening(State::Page, false));
    let half = stage.frame(&mut compose, under(), green(0.5), now);
    let between = [PAGE[0] / 2, 132, PAGE[2] / 2];
    assert!(
        near(half.at(300, 900), between, 2),
        "{:?}",
        half.at(300, 900)
    );
    let whole = stage.frame(&mut compose, None, green(1.0), now);
    assert_eq!(whole.at(300, 900), [0, 255, 0]);
}

#[test]
fn from_full_to_compact_its_outline_goes_there_in_a_moment() {
    let _one = one_software_device();
    let mut stage = Stage::new(HD, false);
    let mut compose = Compose::new(&stage.device).unwrap();
    let began = Instant::now();
    let game = stage.frame(&mut compose, None, None, began);
    let full = Some(page(PICTURE_OPEN, HD, [0, 255, 0, 255], 1.0));
    stage.frame(&mut compose, None, full, began);
    let panel = page(PICTURE_COMPACT, (880, 640), [0, 0, 255, 255], 1.0);
    let mut at = |ms| {
        let now = began + Duration::from_millis(ms);
        stage.frame(&mut compose, None, Some(panel.clone()), now)
    };
    // The panel is where it belongs at once, and what it leaves goes.
    let first = at(0);
    assert_eq!(first.at(960, 300), [255, 0, 0]);
    assert_eq!(first.at(5, 1000), PAGE);
    let later = at(50);
    assert_eq!(later.at(5, 1000), game.at(5, 1000));
    assert_eq!(later.at(500, 300), PAGE);
    assert_eq!(at(200).at(500, 300), game.at(500, 300));
}

/// Every colour is the same in HDR at the paper white, but for the rounding of its curve.
#[test]
fn it_looks_the_same_in_hdr() {
    let _one = one_software_device();
    let now = Instant::now();
    let frame = |hdr| {
        let mut stage = Stage::new(HD, hdr);
        let mut compose = Compose::new(&stage.device).unwrap();
        let failed = opening(State::Failed(Why::Late), false);
        // Its words appear in a moment.
        stage.settled(&mut compose, &failed, now);
        stage.settled(&mut compose, &failed, now + Duration::from_secs(1))
    };
    let (sdr, hdr) = (frame(false), frame(true));
    // Its height is of no matter here: other tests lay buttons out meanwhile.
    let [again, _] = buttons(&opening(State::Failed(Why::Late), false), HD).unwrap();
    let x = again.x + 12;
    let top = (0..HD.1).find(|y| sdr.at(x, *y) == ACCENT);
    let button = (x, top.expect("a button") + again.height / 2);
    for (x, y) in [button, (300, 900), (900, 63), (1600, 500), (1700, 30)] {
        let (sdr, hdr) = (sdr.at(x, y), hdr.at(x, y));
        assert!(near(sdr, hdr, 4), "{x}, {y}: {sdr:?} and {hdr:?}");
    }
}

/// Pictures of every state to look at, and how long recording a frame takes:
/// `cargo test -p romevi-client pictures_of_the_opening -- --ignored --nocapture`.
#[test]
#[ignore = "writes pictures to look at into the temporary folder"]
fn pictures_of_the_opening() {
    let _one = one_software_device();
    let folder = std::env::temp_dir().join("romevi-opening");
    std::fs::create_dir_all(&folder).unwrap();
    let said = Why::Said("the launcher could not start its overlay (its files are missing)".into());
    let states = [
        ("opening", State::Page, 1900),
        ("slow", State::Page, 9200),
        ("launcher", State::Launcher, 9200),
        ("failed", State::Failed(Why::Late), 9200),
        ("failed-said", State::Failed(said), 9200),
        ("failed-ended", State::Failed(Why::Ended), 9200),
    ];
    let sizes = [
        ("1080p", HD, false),
        ("4k", UHD, false),
        ("ultrawide", (3440, 1440), false),
        ("hdr", HD, true),
    ];
    for (size_name, size, hdr) in sizes {
        let mut stage = Stage::new(size, hdr);
        let mut compose = Compose::new(&stage.device).unwrap();
        let mut take = |name: &str, state: &State, ms, compact| {
            let mut opening = opening(state.clone(), compact);
            opening.since = Instant::now();
            let now = opening.since + Duration::from_millis(ms);
            let mut longest = Duration::ZERO;
            while !compose.opening.written(&opening, size) {
                stage.frame(&mut compose, Some(opening.clone()), None, now);
                longest = longest.max(stage.took);
            }
            let frame = stage.settled(&mut compose, &opening, now + Duration::from_secs(1));
            let shape = if compact { "compact" } else { "full" };
            let name = format!("{name}-{shape}-{size_name}");
            println!("{name}: longest {longest:?}, then {:?}", stage.took);
            save(&folder.join(format!("{name}.png")), &frame);
        };
        // The wide and the HDR frame are laid out as the others: one of each kind.
        let few = hdr || size.0 * 9 > size.1 * 16;
        for (index, (name, state, ms)) in states.iter().enumerate() {
            if !few || index % 3 == 0 {
                take(name, state, *ms, false);
                take(name, state, *ms, true);
            }
        }
        if size == HD && !hdr {
            for (language, text, rtl) in LANGUAGES {
                let text = text.map(|(key, said)| (format!("opening.{key}"), said.to_owned()));
                set_words(text.into(), rtl);
                take(&format!("slow-{language}"), &State::Page, 9200, true);
                take(
                    &format!("failed-{language}"),
                    &State::Failed(Why::Ended),
                    9200,
                    true,
                );
            }
            set_words(BTreeMap::new(), false);
        }
    }
    println!("{}", folder.display());
}

/// A language's name, its words by their keys, and whether it reads from right to left.
type Language = (&'static str, [(&'static str, &'static str); 7], bool);

/// One language with long words and one that reads from right to left, only to look at.
const LANGUAGES: [Language; 2] = [
    (
        "german",
        [
            ("title", "ROME VI wird ge\u{f6}ffnet"),
            (
                "slow",
                "Das dauert l\u{e4}nger als sonst. Vielleicht bereitet das Spiel noch seine Shader vor.",
            ),
            ("cancel", "Mit {key} abbrechen"),
            ("failed", "ROME VI wurde nicht ge\u{f6}ffnet"),
            (
                "ended",
                "Der Teil von ROME VI, der diese Seite zeichnet, wurde unerwartet beendet.",
            ),
            ("again", "Erneut versuchen"),
            ("close", "Schlie\u{df}en"),
        ],
        false,
    ),
    (
        "arabic",
        [
            ("title", "جارٍ فتح ROME VI"),
            (
                "slow",
                "يستغرق هذا وقتًا أطول من المعتاد. ربما لا تزال اللعبة تجهّز المظللات.",
            ),
            ("cancel", "اضغط {key} للإلغاء"),
            ("failed", "لم يُفتح ROME VI"),
            (
                "ended",
                "أُغلق جزء ROME VI الذي يرسم هذه الصفحة على نحو غير متوقع.",
            ),
            ("again", "أعد المحاولة"),
            ("close", "إغلاق"),
        ],
        true,
    ),
];

fn save(path: &std::path::Path, frame: &Frame) {
    let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let height = frame.pixels.len() / frame.width;
    let mut encoder = png::Encoder::new(file, frame.width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(frame.pixels.as_flattened())
        .unwrap();
}
