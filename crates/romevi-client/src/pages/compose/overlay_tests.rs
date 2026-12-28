// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's own overlay over a frame, on Direct3D 12's software device (WARP): over
//! everything a server shows, slid from the top, and in no photo of a server's.

use std::ffi::c_void;
use std::sync::Arc;

use base64::Engine;
use romevi_nui::shm::Shared;
use romevi_nui::social::{PICTURE_CLOSED, PICTURE_OPEN};
use romevi_session::Order;
use romevi_session::packet::ToServer;
use romevi_session::photo::Ask;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory4};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::{IUnknown, Interface};

use super::Present;
use super::device::{Compose, transition};
use super::draw::{Content, Shown as Servers, present};
use super::tests::{FRAME_COUNT, keep, present_for};
use crate::pages::dui::Memory;
use crate::pages::notice::{Place, Shown as Notice};
use crate::pages::photo;
use crate::pages::social::{SHOWN_IN_TESTS, Shown};
use crate::pages::voice_badge::Badge;

/// The frame's sides, in pixels, and the bytes of a row read back.
pub(super) const SIDE: u32 = 256;
const PITCH: u32 = SIDE * 4;
/// The places looked at: the middles of the frame's four quarters, from the top.
const LOOKS: usize = 4;
pub(super) type Looks = [[u8; 4]; LOOKS];
/// Colours, as the frame's pixels are: blue, green, red, alpha.
pub(super) const BLUE: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
pub(super) const RED: [u8; 4] = [0, 0, 255, 255];

/// A software device with one frame, which the game drew all blue.
pub(super) struct Stage {
    pub(super) device: ID3D12Device,
    pub(super) queue: ID3D12CommandQueue,
    allocator: ID3D12CommandAllocator,
    pub(super) target: ID3D12Resource,
    views: ID3D12DescriptorHeap,
    readback: ID3D12Resource,
    fence: ID3D12Fence,
    event: HANDLE,
    fenced: u64,
}

pub(super) fn resource(
    device: &ID3D12Device,
    heap: D3D12_HEAP_TYPE,
    description: &D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> ID3D12Resource {
    let mut made: Option<ID3D12Resource> = None;
    let heap = D3D12_HEAP_PROPERTIES {
        Type: heap,
        ..Default::default()
    };
    // SAFETY: plain creation, out pointer to one of ours.
    unsafe {
        device
            .CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                description,
                state,
                None,
                &mut made,
            )
            .unwrap();
    }
    made.unwrap()
}

/// Held by a test for as long as it draws on the software device. Windows' own (d3d10warp.dll) ends
/// the program now and then when several are drawn on at once.
pub(crate) fn one_software_device() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Stage {
    pub(super) fn new() -> Self {
        let sample = DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        };
        let frame = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(SIDE),
            Height: SIDE,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: sample,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        };
        let rows = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: u64::from(SIDE * PITCH),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: sample,
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        // SAFETY: plain creation of objects of this test's own.
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).unwrap();
            let device = device.unwrap();
            let target = resource(
                &device,
                D3D12_HEAP_TYPE_DEFAULT,
                &frame,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            );
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    NumDescriptors: 1,
                    ..Default::default()
                })
                .unwrap();
            device.CreateRenderTargetView(
                &target,
                None,
                views.GetCPUDescriptorHandleForHeapStart(),
            );
            Self {
                queue: device
                    .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                        Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                        ..Default::default()
                    })
                    .unwrap(),
                allocator: device
                    .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                    .unwrap(),
                readback: resource(
                    &device,
                    D3D12_HEAP_TYPE_READBACK,
                    &rows,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                ),
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap(),
                event: CreateEventW(None, false, false, None).unwrap(),
                fenced: 0,
                target,
                views,
                device,
            }
        }
    }

    /// The game's frame, all blue, then what `draw` records into it: what `draw` said, and
    /// the pixels at the left of its quarters.
    pub(super) fn frame(
        &mut self,
        draw: impl FnOnce(&Self, &Present, &ID3D12GraphicsCommandList) -> bool,
    ) -> (bool, Looks) {
        // SAFETY: objects of this test's own; the list has run before anything is read, and what
        // it reads is kept until then.
        unsafe {
            self.allocator.Reset().unwrap();
            let list: ID3D12GraphicsCommandList = self
                .device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &self.allocator, None)
                .unwrap();
            let view = self.views.GetCPUDescriptorHandleForHeapStart();
            list.ClearRenderTargetView(view, &[0.0, 0.0, 1.0, 1.0], None);
            let mut kept: Vec<IUnknown> = Vec::new();
            let mut present = present_for(&self.target, &mut kept);
            (present.width, present.height) = (SIDE, SIDE);
            (present.device, present.list) = (self.device.as_raw(), list.as_raw());
            let drawn = draw(self, &present, &list);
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
            let mut data = std::ptr::null_mut();
            self.readback.Map(0, None, Some(&mut data)).unwrap();
            let rows = std::array::from_fn(|quarter| {
                data.cast::<u8>()
                    .add((quarter * 2 + 1) * (SIDE * PITCH) as usize / (LOOKS * 2))
                    .cast::<[u8; 4]>()
                    .read()
            });
            self.readback.Unmap(0, None);
            (drawn, rows)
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
                            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            Width: SIDE,
                            Height: SIDE,
                            Depth: 1,
                            RowPitch: PITCH,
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

    /// A frame with `content` over it.
    fn draw(
        &mut self,
        compose: &mut Compose,
        servers: Option<Servers>,
        overlay: Option<Shown>,
    ) -> (bool, Looks) {
        self.frame(|stage, present, list| {
            // SAFETY: `kept` is the frame's own list, alive until it has run.
            let hand_over = |object: *mut c_void| unsafe { keep(present.keep_context, object) };
            let content = Content {
                servers,
                overlay,
                ..Content::default()
            };
            // SAFETY: an open list on the device, the frame a render target.
            unsafe {
                compose.draw_all(
                    &stage.device,
                    list,
                    &stage.target,
                    present,
                    0,
                    content,
                    &hand_over,
                )
            }
        })
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // SAFETY: the event is ours and not used again.
        unsafe { CloseHandle(self.event).unwrap() };
    }
}

/// The memory of a picture two pixels tall, `top` over `bottom`, of `state`.
fn picture(state: u32, top: [u8; 4], bottom: [u8; 4]) -> Shared {
    let shared = Shared::create_sized(1, 2).unwrap();
    shared.set_state(state);
    assert!(shared.write(1, 2, true, &[top, bottom].concat()));
    shared
}

fn shown(picture: Shared, share: f32) -> Shown {
    Shown {
        picture: Arc::new(Memory(picture)),
        of: PICTURE_OPEN,
        fresh: true,
        share,
        over: 1.0,
        still: false,
    }
}

/// A server that covers the whole screen, with every sign the framework has over it.
fn a_server_that_covers_all(page: &Shared) -> Servers<'_> {
    Servers {
        picture: Some(page),
        notice: Some(Notice {
            lines: ["Not the player's own overlay".to_owned(), String::new()],
            place: Place::Whole,
        }),
        badge: Some(Badge::Talking),
        ..Servers::default()
    }
}

#[test]
fn the_overlay_lies_over_everything_a_server_shows() {
    let _one = one_software_device();
    let mut stage = Stage::new();
    let mut compose = Compose::new(&stage.device).unwrap();
    let page = picture(0, RED, RED);
    let servers = || Some(a_server_that_covers_all(&page));
    // Without it the server has the whole screen.
    let (drawn, rows) = stage.draw(&mut compose, servers(), None);
    assert!(drawn && rows.iter().all(|pixel| *pixel != BLUE));
    let overlay = shown(picture(PICTURE_OPEN, GREEN, GREEN), 1.0);
    let (drawn, rows) = stage.draw(&mut compose, servers(), Some(overlay));
    assert!(drawn);
    assert_eq!(rows, [GREEN; LOOKS], "nothing of the server's shows");
}

#[test]
fn it_slides_down_from_the_top_with_its_lower_edge_first() {
    let _one = one_software_device();
    let mut stage = Stage::new();
    let mut compose = Compose::new(&stage.device).unwrap();
    let mut overlay = shown(picture(PICTURE_OPEN, GREEN, RED), 0.0);
    let (drawn, rows) = stage.draw(&mut compose, None, Some(overlay.clone()));
    assert_eq!((drawn, rows), (false, [BLUE; LOOKS]));
    // A quarter: the picture's last row at the top of the screen, the game below it.
    overlay.share = 0.25;
    let (drawn, rows) = stage.draw(&mut compose, None, Some(overlay.clone()));
    assert_eq!((drawn, rows), (true, [RED, BLUE, BLUE, BLUE]));
    overlay.share = 1.0;
    let (_, rows) = stage.draw(&mut compose, None, Some(overlay));
    assert_eq!((rows[0], rows[3]), (GREEN, RED));
    // Closed: the frame is the game's alone, and nothing was recorded.
    let (drawn, rows) = stage.draw(&mut compose, None, None);
    assert_eq!((drawn, rows), (false, [BLUE; LOOKS]));
}

#[test]
fn a_toast_is_never_shown_as_the_overlay_nor_the_overlay_as_a_toast() {
    let _one = one_software_device();
    let mut stage = Stage::new();
    let mut compose = Compose::new(&stage.device).unwrap();
    let overlay = shown(picture(PICTURE_OPEN, GREEN, GREEN), 1.0);
    let memory = Arc::clone(&overlay.picture);
    stage.draw(&mut compose, None, Some(overlay.clone()));
    // Sliding up: the page has drawn its toasts by now, and the overlay's own picture stays.
    memory.0.set_state(PICTURE_CLOSED);
    assert!(memory.0.write(1, 2, true, &RED.repeat(2)));
    let closing = Shown {
        fresh: false,
        ..overlay.clone()
    };
    let (_, rows) = stage.draw(&mut compose, None, Some(closing));
    assert_eq!(rows, [GREEN; LOOKS]);
    let toast = Shown {
        of: PICTURE_CLOSED,
        ..overlay.clone()
    };
    let (_, rows) = stage.draw(&mut compose, None, Some(toast));
    assert_eq!(rows, [RED; LOOKS]);
    // Opened again before the page has drawn for it: nothing, not the toast over the screen.
    let (drawn, rows) = stage.draw(&mut compose, None, Some(overlay));
    assert_eq!((drawn, rows), (false, [BLUE; LOOKS]));
}

/// How long a photo may take on a busy PC.
const PHOTO_PATIENCE: std::time::Duration = std::time::Duration::from_secs(60);

/// The whole way of a photo a server asks for, through the runtime's own call of each frame.
#[test]
fn a_server_s_photo_of_a_frame_with_the_overlay_open_does_not_show_it() {
    let _frames = FRAME_COUNT.lock().unwrap_or_else(|e| e.into_inner());
    let _photos = photo::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _allowed = crate::pages::permissions::tests::ALONE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    photo::clear();
    // A launcher that goes on answering: a yes counts for a few seconds only.
    let launcher_answers = || {
        let screenshots = [romevi_session::permission::SCREENSHOTS];
        crate::pages::permissions::tests::heard(&screenshots, &screenshots);
    };
    let _one = one_software_device();
    let mut stage = Stage::new();
    let overlay = shown(picture(PICTURE_OPEN, GREEN, GREEN), 1.0);
    *SHOWN_IN_TESTS.lock().unwrap() = Some(overlay);
    launcher_answers();
    photo::receive(&[Order::Photo(Ask {
        id: 7,
        width: 64,
        camera: None,
    })]);
    // SAFETY: the stage describes its frame as the runtime does.
    let mut frame = || stage.frame(|_, described, _| unsafe { present(described) });
    let (drawn, rows) = frame();
    assert!(drawn);
    assert_eq!(rows, [GREEN; LOOKS], "the player sees the overlay");
    // The frame after: the copy has run, and is read.
    launcher_answers();
    frame();
    *SHOWN_IN_TESTS.lock().unwrap() = None;
    let end = std::time::Instant::now() + PHOTO_PATIENCE;
    let part = loop {
        assert!(std::time::Instant::now() < end, "no photo came");
        launcher_answers();
        match photo::requests().pop() {
            Some(ToServer::PhotoPart(part)) => break part,
            Some(other) => panic!("no photo: {other:?}"),
            // Being encoded, on a thread of its own.
            None => std::thread::yield_now(),
        }
    };
    photo::clear();
    crate::pages::permissions::clear();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&part.png)
        .unwrap();
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; decoder.output_buffer_size().unwrap()];
    decoder.next_frame(&mut pixels).unwrap();
    // Red, green, blue, alpha: the game's own blue, and nothing else.
    let blue = [0, 0, 255, 255].repeat((part.width * part.height) as usize);
    assert!(pixels == blue, "the photo is of the game alone");
}
