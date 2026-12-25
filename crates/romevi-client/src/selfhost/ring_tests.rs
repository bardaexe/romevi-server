// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's overlay on every frame of a swap chain that is presented from a thread of its own,
//! as frame generation does, by a graphics card that is behind and a host that is late. On Direct3D
//! 12's software device (WARP); the swap chain is a stand-in: back buffers of the test's.

use std::sync::Arc;

use romevi_nui::shm::Shared;
use romevi_nui::social::PICTURE_OPEN;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory4};
use windows::core::Interface;

use super::{Chain, Frame, MOST_SLOTS, wait};
use crate::pages::compose::{FRAME_COUNT, Said, one_software_device, taken, transition};
use crate::pages::dui::Memory;
use crate::pages::photo;
use crate::pages::social::{SHOWN_IN_TESTS, Shown};

/// The side of a back buffer, in pixels, and the bytes of a row of it read back.
const SIDE: u32 = 4;
const PITCH: u32 = D3D12_TEXTURE_DATA_PITCH_ALIGNMENT;
/// The back buffers the stand-in turns through, as Streamline's has.
const BACK_BUFFERS: usize = 3;
/// Every so many presented frames is one of the game's; those between were generated.
const RATE: usize = 2;
/// The game's own frame and a generated one: blue, green, red, alpha.
const REAL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const GENERATED: [f32; 4] = [0.0, 0.0, 0.5, 1.0];

/// The picture numbered `number`: opaque, of a colour no frame of the game's has.
fn colour(number: u8) -> [u8; 4] {
    [0, 255, number, 255]
}

/// A swap chain's back buffers, the generator that presents them, and what each showed.
struct Generator {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    chain: Chain,
    backs: Vec<ID3D12Resource>,
    views: ID3D12DescriptorHeap,
    step: usize,
    /// What the graphics card waits for before it goes on.
    gate: ID3D12Fence,
    done: ID3D12Fence,
    presented: usize,
    /// Each presented frame's picture, and what the lists that made it are in.
    seen: Vec<(ID3D12Resource, [ID3D12CommandAllocator; 2])>,
}

fn resource(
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
        device.CreateCommittedResource(
            &heap,
            D3D12_HEAP_FLAG_NONE,
            description,
            state,
            None,
            &mut made,
        )
    }
    .unwrap();
    made.unwrap()
}

/// One sample a pixel.
const SAMPLE: DXGI_SAMPLE_DESC = DXGI_SAMPLE_DESC {
    Count: 1,
    Quality: 0,
};

impl Generator {
    fn new() -> Self {
        let back = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(SIDE),
            Height: SIDE,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: SAMPLE,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        };
        // SAFETY: plain creation of objects of this test's own.
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).unwrap();
            let device = device.unwrap();
            let heap = D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: BACK_BUFFERS as u32,
                ..Default::default()
            };
            let direct = D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            };
            Self {
                queue: device.CreateCommandQueue(&direct).unwrap(),
                chain: Chain::default(),
                backs: (0..BACK_BUFFERS)
                    .map(|_| {
                        resource(
                            &device,
                            D3D12_HEAP_TYPE_DEFAULT,
                            &back,
                            D3D12_RESOURCE_STATE_PRESENT,
                        )
                    })
                    .collect(),
                views: device.CreateDescriptorHeap(&heap).unwrap(),
                step: device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV)
                    as usize,
                gate: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap(),
                done: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap(),
                presented: 0,
                seen: Vec::new(),
                device,
            }
        }
    }

    /// The graphics card does nothing of what comes next before `gate` is at `value`.
    fn hold(&self, value: u64) {
        // SAFETY: a live queue and fence.
        unsafe { self.queue.Wait(&self.gate, value) }.unwrap();
    }

    fn release(&self, value: u64) {
        // SAFETY: a live fence.
        unsafe { self.gate.Signal(value) }.unwrap();
    }

    /// Run what `record` records.
    fn run(&self, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> ID3D12CommandAllocator {
        // SAFETY: plain Direct3D 12 on live objects; the allocator is kept until the list has run.
        unsafe {
            let allocator: ID3D12CommandAllocator = self
                .device
                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                .unwrap();
            let list: ID3D12GraphicsCommandList = self
                .device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
                .unwrap();
            record(&list);
            list.Close().unwrap();
            self.queue
                .ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            allocator
        }
    }

    /// One presented frame: the generator puts a picture into the back buffer, `Present` is seen by
    /// us, and what the screen would show is kept.
    fn present(&mut self) {
        let index = self.presented % BACK_BUFFERS;
        let colour = match self.presented % RATE {
            0 => GENERATED,
            _ => REAL,
        };
        let back = self.backs[index].clone();
        let (present, target) = (
            D3D12_RESOURCE_STATE_PRESENT,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
        );
        let painted = self.run(|list| {
            // SAFETY: an open list and live objects of this test's.
            unsafe {
                let mut view = self.views.GetCPUDescriptorHandleForHeapStart();
                view.ptr += index * self.step;
                self.device.CreateRenderTargetView(&back, None, view);
                list.ResourceBarrier(&[transition(&back, present, target)]);
                list.ClearRenderTargetView(view, &colour, None);
                list.ResourceBarrier(&[transition(&back, target, present)]);
            }
        });
        let frame = Frame {
            back: back.clone(),
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            width: SIDE,
            height: SIDE,
        };
        self.chain.draw(&self.queue, &self.device, &frame).unwrap();
        let rows = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: u64::from(SIDE * PITCH),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: SAMPLE,
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let screen = resource(
            &self.device,
            D3D12_HEAP_TYPE_READBACK,
            &rows,
            D3D12_RESOURCE_STATE_COPY_DEST,
        );
        let copied = self.run(|list| copy_out(list, &back, &screen));
        self.seen.push((screen, [painted, copied]));
        self.presented += 1;
    }

    /// Each presented frame's middle pixel, once the graphics card has run them all.
    fn shown(&mut self) -> Vec<[u8; 4]> {
        // SAFETY: live objects; every buffer is read after the list that wrote it has run.
        unsafe {
            let value = self.presented as u64;
            self.queue.Signal(&self.done, value).unwrap();
            assert!(wait(&self.done, value), "the graphics card ran everything");
            self.seen
                .drain(..)
                .map(|(screen, _)| {
                    let mut data = std::ptr::null_mut();
                    screen.Map(0, None, Some(&mut data)).unwrap();
                    let middle = (SIDE / 2 * PITCH + SIDE / 2 * 4) as usize;
                    let pixel = data.cast::<u8>().add(middle).cast::<[u8; 4]>().read();
                    screen.Unmap(0, None);
                    pixel
                })
                .collect()
        }
    }
}

/// `back`, in the present state, copied into `screen`.
fn copy_out(list: &ID3D12GraphicsCommandList, back: &ID3D12Resource, screen: &ID3D12Resource) {
    // SAFETY: borrowed pointers the locations never release; an open list.
    unsafe {
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(screen),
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
            pResource: std::mem::transmute_copy(back),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                SubresourceIndex: 0,
            },
        };
        let (present, source) = (
            D3D12_RESOURCE_STATE_PRESENT,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        );
        list.ResourceBarrier(&[transition(back, present, source)]);
        list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        list.ResourceBarrier(&[transition(back, source, present)]);
    }
}

/// `test` with a generator and the overlay open over it, its host's memory in the test's hands.
/// The generator presents on a thread of its own, as Streamline's does.
fn with_the_overlay_open(test: impl FnOnce(&mut Generator, &Shared) + Send) {
    let _frames = FRAME_COUNT.lock().unwrap_or_else(|e| e.into_inner());
    let _photos = photo::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    photo::clear();
    let _one = one_software_device();
    let memory = Arc::new(Memory(Shared::create_sized(SIDE, SIDE).unwrap()));
    memory.0.set_state(PICTURE_OPEN);
    *SHOWN_IN_TESTS.lock().unwrap() = Some(Shown {
        picture: Arc::clone(&memory),
        of: PICTURE_OPEN,
        fresh: true,
        share: 1.0,
        over: 1.0,
        still: false,
    });
    let mut generator = Generator::new();
    taken();
    let ended = std::thread::scope(|scope| {
        let generator = &mut generator;
        scope.spawn(move || test(generator, &memory.0)).join()
    });
    *SHOWN_IN_TESTS.lock().unwrap() = None;
    if let Err(panic) = ended {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn every_frame_carries_the_overlay_and_its_own_picture_while_the_card_is_behind() {
    with_the_overlay_open(|generator, host| {
        generator.hold(1);
        // More than the three that DXGI lets wait, a new picture for each.
        let pictures: Vec<_> = (1..=MOST_SLOTS as u8).map(colour).collect();
        for picture in &pictures {
            assert!(host.write(1, 1, true, picture));
            generator.present();
        }
        generator.release(1);
        assert_eq!(generator.shown(), pictures);
        let Said {
            with,
            without,
            behind,
            pictures,
            ..
        } = taken();
        assert_eq!(pictures, MOST_SLOTS as u64);
        assert_eq!((with, without), (MOST_SLOTS as u64, 0));
        assert_eq!(behind, MOST_SLOTS - 1);
        // Caught up: the lists are used again, none is made.
        for _ in 0..MOST_SLOTS {
            generator.present();
            generator.shown();
        }
        assert_eq!(generator.chain.ring.len(), MOST_SLOTS);
    });
}

#[test]
fn a_card_further_behind_is_waited_for_and_no_frame_goes_without() {
    with_the_overlay_open(|generator, host| {
        assert!(host.write(1, 1, true, &colour(1)));
        generator.hold(1);
        for _ in 0..MOST_SLOTS {
            generator.present();
        }
        // The next one waits until the card goes on.
        let gate = generator.gate.clone();
        std::thread::scope(|scope| {
            // SAFETY: a live fence.
            scope.spawn(move || unsafe { gate.Signal(1) }.unwrap());
            for _ in 0..MOST_SLOTS {
                generator.present();
            }
        });
        assert_eq!(generator.shown(), [colour(1); 2 * MOST_SLOTS]);
        assert_eq!(generator.chain.ring.len(), MOST_SLOTS);
        assert_eq!(taken().without, 0);
    });
}

#[test]
fn a_host_that_is_late_or_draws_nothing_leaves_its_last_picture() {
    with_the_overlay_open(|generator, host| {
        assert!(host.write(1, 1, true, &colour(1)));
        generator.present();
        // Frames come while the host writes, then it gives the picture up.
        let written = host.write_with(1, 1, |pixels| {
            pixels.fill(0);
            (0..5).for_each(|_| generator.present());
            None
        });
        assert!(!written);
        generator.present();
        // A page between two pictures: nothing on it shows.
        assert!(host.write(1, 1, false, &[0; 4]));
        generator.present();
        // The host pauses, and goes on.
        generator.present();
        assert!(host.write(1, 1, true, &colour(2)));
        generator.present();
        let shown = generator.shown();
        let (last, before) = shown.split_last().unwrap();
        assert_eq!((*last, before), (colour(2), &[colour(1); 9][..]));
        assert_eq!(taken().without, 0);
    });
}

#[test]
fn a_picture_of_which_only_a_part_is_sent_is_whole_on_the_screen() {
    with_the_overlay_open(|generator, host| {
        const PIXELS: usize = (SIDE * SIDE) as usize;
        let middle = (SIDE / 2 * SIDE + SIDE / 2) as usize;
        let mut page = [colour(1); PIXELS];
        let mut show = |generator: &mut Generator, at: usize, number: u8| {
            page[at] = colour(number);
            assert!(host.write(SIDE, SIDE, true, page.as_flattened()));
            generator.present();
        };
        // The pixel looked at changes, then others around it, then it again.
        let steps = [
            (middle, 2),
            (0, 3),
            (PIXELS - 1, 4),
            (middle, 5),
            (1, 6),
            (1, 7),
        ];
        for (at, number) in steps {
            show(generator, at, number);
        }
        // Pictures that no frame took, and one of which nothing changed.
        page[middle] = colour(8);
        for number in [9, 10, 10] {
            page[3] = colour(number);
            assert!(host.write(SIDE, SIDE, true, page.as_flattened()));
        }
        generator.present();
        let numbers = [2, 2, 2, 5, 5, 5, 8];
        assert_eq!(generator.shown(), numbers.map(colour));
    });
}
