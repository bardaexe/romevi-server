// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! On Windows' software device: a page goes into the game's picture after the game has drawn it and
//! before the game lays its HUD over it, though all of the game's lists are submitted at once.

use std::sync::Arc;

use romevi_game::viewport::Eye;
use romevi_nui::shm::Shared;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::super::depth;
use super::super::overlay_tests::{RED, SIDE, Stage, one_software_device, resource};
use super::super::world::{IN_TEST, World};
use super::follow::PATIENCE;
use super::steps::{DRAWN_INTO, Side, turn};
use super::*;
use crate::pages::dui::{Drawn, Memory};

/// Bytes of a pixel, and of one row in a buffer the processor reads.
const PIXEL: u32 = 4;
const PITCH: u32 = SIDE * PIXEL;
/// What the pixels hold: ten bits each of red, green and blue, from the lowest.
const FULL: u32 = 0x3FF;
const RED_10: u32 = FULL;
const GREEN_10: u32 = FULL << 10;
const BLUE_10: u32 = FULL << 20;
const COLOURS: u32 = RED_10 | GREEN_10 | BLUE_10;

const NEW: Side = (
    D3D12_BARRIER_SYNC_NONE,
    D3D12_BARRIER_ACCESS_NO_ACCESS,
    D3D12_BARRIER_LAYOUT_UNDEFINED,
);
const READ: Side = (
    D3D12_BARRIER_SYNC_ALL_SHADING,
    D3D12_BARRIER_ACCESS_SHADER_RESOURCE,
    D3D12_BARRIER_LAYOUT_GENERIC_READ,
);

fn eye() -> Eye {
    Eye {
        position: [0.0; 3],
        right: [1.0, 0.0, 0.0],
        up: [0.0, 0.0, 1.0],
        forward: [0.0, 1.0, 0.0],
        half: [1.0, 1.0],
        jitter: [0.0, 0.0],
        near: 0.05,
        far: 10_000.0,
        size: [SIDE / 2, SIDE / 2],
    }
}

/// The game's picture, with what its lists need.
struct Game {
    picture: ID3D12Resource,
    views: ID3D12DescriptorHeap,
    rows: ID3D12Resource,
    kept: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList7)>,
}

impl Game {
    fn new(stage: &Stage) -> Self {
        let sample = DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        };
        let picture = resource(
            &stage.device,
            D3D12_HEAP_TYPE_DEFAULT,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: u64::from(SIDE),
                Height: SIDE,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_R10G10B10A2_UNORM,
                SampleDesc: sample,
                Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                ..Default::default()
            },
            D3D12_RESOURCE_STATE_COMMON,
        );
        let rows = resource(
            &stage.device,
            D3D12_HEAP_TYPE_READBACK,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: u64::from(SIDE * PITCH),
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: sample,
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            },
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        // SAFETY: plain creation of objects of this test's own.
        let views = unsafe {
            let views: ID3D12DescriptorHeap = stage
                .device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    NumDescriptors: 1,
                    ..Default::default()
                })
                .unwrap();
            let view = views.GetCPUDescriptorHandleForHeapStart();
            stage.device.CreateRenderTargetView(&picture, None, view);
            views
        };
        Self {
            picture,
            views,
            rows,
            kept: Vec::new(),
        }
    }

    /// One closed list of the game's.
    fn list(
        &mut self,
        stage: &Stage,
        record: impl FnOnce(&Self, &ID3D12GraphicsCommandList7),
    ) -> Option<ID3D12CommandList> {
        // SAFETY: plain creation; both are kept until the test ends.
        unsafe {
            let allocator: ID3D12CommandAllocator = stage
                .device
                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                .unwrap();
            let list: ID3D12GraphicsCommandList7 = stage
                .device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
                .unwrap();
            record(self, &list);
            list.Close().unwrap();
            let submitted = list.cast().ok();
            self.kept.push((allocator, list));
            submitted
        }
    }

    /// The game's barrier, and what the followed method does with it when a camera reads (there is
    /// no game here to read one from).
    fn turns(&self, list: &ID3D12GraphicsCommandList7, from: Side, to: Side) {
        // SAFETY: an open list of this test's own; the picture is as the list before left it.
        unsafe { turn(list, &self.picture, from, to) };
        let barrier = D3D12_TEXTURE_BARRIER {
            SyncBefore: from.0,
            SyncAfter: to.0,
            AccessBefore: from.1,
            AccessAfter: to.1,
            LayoutBefore: from.2,
            LayoutAfter: to.2,
            // SAFETY: a borrowed pointer; the barrier never releases it.
            pResource: unsafe { std::mem::transmute_copy(&self.picture) },
            ..Default::default()
        };
        assert!(concerns(&barrier));
        let list: windows::core::IUnknown = list.cast().unwrap();
        seen(list.as_raw() as usize, &barrier, eye());
    }

    fn clear(&self, list: &ID3D12GraphicsCommandList7, colour: [f32; 4], lower_edge: u32) {
        let part = windows::Win32::Foundation::RECT {
            left: 0,
            top: 0,
            right: SIDE as i32,
            bottom: lower_edge as i32,
        };
        // SAFETY: an open list, and the picture is a render target there.
        unsafe {
            let view = self.views.GetCPUDescriptorHandleForHeapStart();
            list.ClearRenderTargetView(view, &colour, Some(&[part]));
        }
    }

    /// One frame of the game in one submission: its world, all blue, done in the next list, and in
    /// the last a HUD, green, over the upper half. The pixels in the upper half and in the lower.
    fn frame(&mut self, stage: &mut Stage) -> [u32; 2] {
        let lists = [
            self.list(stage, |game, list| {
                game.turns(list, NEW, DRAWN_INTO);
                game.clear(list, [0.0, 0.0, 1.0, 1.0], SIDE);
            }),
            self.list(stage, |game, list| game.turns(list, DRAWN_INTO, READ)),
            self.list(stage, |game, list| {
                game.turns(list, READ, DRAWN_INTO);
                game.clear(list, [0.0, 1.0, 0.0, 1.0], SIDE / 2);
                game.turns(list, DRAWN_INTO, READ);
            }),
            self.list(stage, |game, list| game.copy_out(list)),
        ];
        // SAFETY: closed lists of this test's own.
        unsafe { stage.queue.ExecuteCommandLists(&lists) };
        // Its end waits until all of these have run.
        stage.frame(|_, _, _| false);
        [SIDE / 4, SIDE * 3 / 4].map(|row| self.pixel(row))
    }

    fn copy_out(&self, list: &ID3D12GraphicsCommandList7) {
        // SAFETY: borrowed pointers the locations never release; an open list.
        unsafe {
            let copied = (
                D3D12_BARRIER_SYNC_COPY,
                D3D12_BARRIER_ACCESS_COPY_SOURCE,
                D3D12_BARRIER_LAYOUT_COPY_SOURCE,
            );
            turn(list, &self.picture, READ, copied);
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&self.rows),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: DXGI_FORMAT_R10G10B10A2_UNORM,
                            Width: SIDE,
                            Height: SIDE,
                            Depth: 1,
                            RowPitch: PITCH,
                        },
                    },
                },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&self.picture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    SubresourceIndex: 0,
                },
            };
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            turn(list, &self.picture, copied, READ);
        }
    }

    /// The colours of the first pixel in `row`, once its copy has run.
    fn pixel(&self, row: u32) -> u32 {
        let mut data = std::ptr::null_mut();
        // SAFETY: a buffer of this test's own, `SIDE` rows long.
        unsafe {
            self.rows.Map(0, None, Some(&mut data)).unwrap();
            let pixel = data.cast::<u8>().add((row * PITCH) as usize);
            let pixel = pixel.cast::<u32>().read();
            self.rows.Unmap(0, None);
            pixel & COLOURS
        }
    }
}

/// A red page that fills the picture, for every frame of the game's.
fn put_up_a_page() {
    let shared = Shared::create().unwrap();
    assert!(shared.write(1, 1, true, &RED));
    let memory = Arc::new(Memory(shared));
    let corners = [[-1.0, 1.0], [1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]];
    IN_TEST.set(Some(Box::new(move |_| World {
        duis: vec![Drawn {
            id: 1,
            memory: Arc::clone(&memory),
            quads: vec![corners.map(|[x, y]| [x, y, 0.5, 1.0])],
        }],
        depth: None,
    })));
}

#[test]
fn a_page_goes_into_the_game_s_picture_under_its_hud() {
    let _one = one_software_device();
    let mut stage = Stage::new();
    // SAFETY: a live device; the lists of this test are made on the same.
    unsafe { depth::install(&stage.device) };
    if depth::refused() {
        eprintln!("this software device has no enhanced barriers: nothing to test here");
        return;
    }
    depth::want(true);
    shown_as(0, 0.0);
    put_up_a_page();
    let mut game = Game::new(&stage);
    // Not known yet which picture is the world's: the game's frame as it is.
    assert_eq!(place(false), Where::Waiting);
    assert_eq!(game.frame(&mut stage), [GREEN_10, BLUE_10]);
    for _ in 0..choose::WINDOW {
        presented(true);
    }
    for _ in 0..3 {
        assert_eq!(game.frame(&mut stage), [GREEN_10, RED_10]);
        assert_eq!(place(false), Where::Scene);
    }
    // The world is drawn, and its picture is not found any more.
    for _ in 0..=PATIENCE {
        presented(true);
    }
    assert_eq!(place(false), Where::Over);
    // Found again.
    assert_eq!(game.frame(&mut stage), [GREEN_10, RED_10]);
    assert_eq!(place(false), Where::Scene);
    IN_TEST.set(None);
    assert_eq!(game.frame(&mut stage), [GREEN_10, BLUE_10]);
    depth::want(false);
}
