// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Everything of ours that a present makes, uses again and lets go of, on this PC's own graphics card
//! with Direct3D 12's debug layer and its GPU-based validation watching: a real swap chain presented
//! from a thread that is not the one that draws, as DLSS frame generation presents, with several
//! presents on their way, pictures of changing sizes, the notice coming and going, buffers that change
//! size and swap chains made anew on another queue. Run by hand (it needs a card, Windows' Graphics
//! Tools and a window):
//!
//! ```text
//! cargo test -p romevi-client --lib a_real_card -- --ignored --nocapture
//! ```

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use romevi_nui::shm::Shared;
use romevi_nui::social::{PICTURE_COMPACT, PICTURE_OPEN};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_OVERLAPPED};
use windows::core::{Interface, w};

use super::{Chain, frame, queue, settle, wait};
use crate::pages::compose::{FRAME_COUNT, one_software_device, transition};
use crate::pages::dui::Memory;
use crate::pages::notice;
use crate::pages::social::{SHOWN_IN_TESTS, Shown};

const BACK_BUFFERS: u32 = 3;
const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R10G10B10A2_UNORM;
/// The sizes the buffers go through, and those of the overlay's pictures.
const SIZES: [(u32, u32); 2] = [(1920, 1080), (1280, 720)];
const PICTURES: [(u32, u32, u32); 2] = [(1280, 720, PICTURE_OPEN), (880, 640, PICTURE_COMPACT)];
/// Swap chains made one after the other, the times each changes size, and the frames between.
const CHAINS: u32 = 4;
const RESIZES: u32 = 4;
const FRAMES: u32 = 90;

fn debugged() -> ID3D12Device {
    // SAFETY: plain creation, before any device of this test.
    unsafe {
        let mut debug: Option<ID3D12Debug1> = None;
        D3D12GetDebugInterface(&mut debug).expect("Windows' Graphics Tools are not installed");
        let debug = debug.unwrap();
        debug.EnableDebugLayer();
        debug.SetEnableGPUBasedValidation(true);
        debug.SetEnableSynchronizedCommandQueueValidation(true);
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut device).unwrap();
        device.unwrap()
    }
}

/// What the debug layer found, errors first.
fn found(device: &ID3D12Device) -> Vec<String> {
    let watch: ID3D12InfoQueue = device.cast().unwrap();
    let mut found = Vec::new();
    // SAFETY: each message is copied out while its memory lives.
    unsafe {
        for index in 0..watch.GetNumStoredMessages() {
            let mut length = 0;
            let _ = watch.GetMessage(index, None, &mut length);
            let mut memory = vec![0u64; length.div_ceil(8)];
            let message = memory.as_mut_ptr().cast::<D3D12_MESSAGE>();
            if watch.GetMessage(index, Some(message), &mut length).is_err() {
                continue;
            }
            let message = &*message;
            let words = std::slice::from_raw_parts(
                message.pDescription.cast::<u8>(),
                message.DescriptionByteLength.saturating_sub(1),
            );
            if message.Severity.0 <= D3D12_MESSAGE_SEVERITY_WARNING.0 {
                found.push(format!(
                    "{:?} {:?}: {}",
                    message.Severity,
                    message.ID,
                    String::from_utf8_lossy(words)
                ));
            }
        }
        watch.ClearStoredMessages();
    }
    found
}

/// The layer watches: it tells of an allocator emptied while a list still records into it.
fn sees_a_fault(device: &ID3D12Device) {
    // SAFETY: Direct3D 12 on live objects; what is wrong here on purpose is an error's answer.
    unsafe {
        let direct = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(direct).unwrap();
        let list: ID3D12GraphicsCommandList = device
            .CreateCommandList(0, direct, &allocator, None)
            .unwrap();
        assert!(allocator.Reset().is_err());
        list.Close().unwrap();
    }
    assert!(!found(device).is_empty(), "the debug layer says nothing");
}

/// The program with a swap chain: what a game and its frame generation do.
struct Program {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    chain: IDXGISwapChain3,
    window: HWND,
    views: ID3D12DescriptorHeap,
    fence: ID3D12Fence,
    lists: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList, u64)>,
    presented: u64,
}

// SAFETY: Direct3D 12 objects are free-threaded, and the window is only named.
unsafe impl Send for Program {}

impl Program {
    fn new(device: &ID3D12Device) -> Self {
        let (width, height) = SIZES[0];
        // SAFETY: plain creation of objects of this test's own.
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
            let commands: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())
                .unwrap();
            let window = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("romevi card test"),
                WS_OVERLAPPED,
                0,
                0,
                width as i32,
                height as i32,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: FORMAT,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: BACK_BUFFERS,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            let chain = factory
                .CreateSwapChainForHwnd(&commands, window, &desc, None, None)
                .unwrap();
            queue(chain.as_raw() as usize, Some(commands.clone()));
            let views = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    NumDescriptors: 1,
                    ..Default::default()
                })
                .unwrap();
            let lists = (0..BACK_BUFFERS)
                .map(|_| {
                    let direct = D3D12_COMMAND_LIST_TYPE_DIRECT;
                    let allocator: ID3D12CommandAllocator =
                        device.CreateCommandAllocator(direct).unwrap();
                    let list: ID3D12GraphicsCommandList = device
                        .CreateCommandList(0, direct, &allocator, None)
                        .unwrap();
                    list.Close().unwrap();
                    (allocator, list, 0)
                })
                .collect();
            Self {
                queue: commands,
                chain: chain.cast().unwrap(),
                window,
                views,
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap(),
                lists,
                presented: 0,
                device: device.clone(),
            }
        }
    }

    /// The generator's thread: its own picture into the back buffer, ours over it, the present.
    fn present(&mut self) {
        let at = self.presented as usize % self.lists.len();
        // SAFETY: plain Direct3D 12 on live objects; a list is used again once it has run.
        unsafe {
            if self.fence.GetCompletedValue() < self.lists[at].2 {
                assert!(wait(&self.fence, self.lists[at].2));
            }
            let (allocator, list, value) = &mut self.lists[at];
            let back: ID3D12Resource = self
                .chain
                .GetBuffer(self.chain.GetCurrentBackBufferIndex())
                .unwrap();
            allocator.Reset().unwrap();
            list.Reset(&*allocator, None).unwrap();
            let view = self.views.GetCPUDescriptorHandleForHeapStart();
            self.device.CreateRenderTargetView(&back, None, view);
            let (present, target) = (
                D3D12_RESOURCE_STATE_PRESENT,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            );
            list.ResourceBarrier(&[transition(&back, present, target)]);
            list.ClearRenderTargetView(view, &[0.1, 0.2, 0.3, 1.0], None);
            list.ResourceBarrier(&[transition(&back, target, present)]);
            list.Close().unwrap();
            drop(back);
            self.queue
                .ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            frame(self.chain.as_raw());
            self.chain.Present(0, DXGI_PRESENT(0)).ok().unwrap();
            self.presented += 1;
            *value = self.presented;
            self.queue.Signal(&self.fence, *value).unwrap();
        }
    }

    /// The program's own flush, as it owes DXGI before its buffers change.
    fn flush(&mut self) {
        // SAFETY: live objects.
        unsafe { self.queue.Signal(&self.fence, self.presented) }.unwrap();
        assert!(wait(&self.fence, self.presented));
    }

    fn resize(&mut self, (width, height): (u32, u32)) {
        self.flush();
        settle(self.chain.as_raw() as usize);
        let none = DXGI_SWAP_CHAIN_FLAG(0);
        // SAFETY: nothing of the test's holds a buffer.
        unsafe {
            self.chain
                .ResizeBuffers(BACK_BUFFERS, width, height, FORMAT, none)
        }
        .expect("nothing holds a back buffer");
    }
}

#[test]
#[ignore = "by hand: it needs a graphics card, Windows' Graphics Tools and a window"]
fn a_real_card_finds_no_fault_in_what_a_present_makes_and_lets_go() {
    let _frames = FRAME_COUNT.lock().unwrap_or_else(|e| e.into_inner());
    let _one = one_software_device();
    let device = debugged();
    sees_a_fault(&device);
    let memory = Arc::new(Memory(Shared::create_sized(1280, 720).unwrap()));
    let ended = AtomicBool::new(false);
    let mut faults = Vec::new();
    std::thread::scope(|scope| {
        // The overlay's host: a new picture every few milliseconds, now and then of another shape.
        scope.spawn(|| {
            let mut number = 0u32;
            while !ended.load(Ordering::Acquire) {
                number += 1;
                let (width, height, of) = PICTURES[(number / 60 % 2) as usize];
                memory.0.set_state(of);
                memory.0.write_with(width, height, |pixels| {
                    // A part of it, as a page changes; now and then all.
                    let part = pixels.len() / (number % 5 + 1) as usize;
                    pixels[..part].fill(number as u8 | 1);
                    Some(true)
                });
                *SHOWN_IN_TESTS.lock().unwrap() = Some(Shown {
                    picture: Arc::clone(&memory),
                    of,
                    fresh: true,
                    share: 1.0,
                    over: 1.0,
                    still: false,
                });
                // The notice counts down, goes and comes.
                match number % 50 {
                    0 => notice::show(Instant::now() + Duration::from_secs(9)),
                    25 => notice::hide(),
                    _ => {}
                }
                std::thread::sleep(Duration::from_millis(4));
            }
        });
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for _ in 0..CHAINS {
                let mut program = Program::new(&device);
                for resized in 0..RESIZES {
                    let presenting = &mut program;
                    std::thread::scope(|other| {
                        other.spawn(move || (0..FRAMES).for_each(|_| presenting.present()));
                    });
                    program.resize(SIZES[(resized as usize + 1) % SIZES.len()]);
                }
                program.flush();
                let window = program.window;
                drop(program);
                // SAFETY: the test's own window.
                let _ = unsafe { DestroyWindow(window) };
                faults.extend(found(&device));
            }
        }));
        ended.store(true, Ordering::Release);
        if let Err(panic) = run {
            std::panic::resume_unwind(panic);
        }
    });
    *SHOWN_IN_TESTS.lock().unwrap() = None;
    notice::hide();
    faults.sort();
    faults.dedup();
    // SAFETY: a plain query.
    unsafe { device.GetDeviceRemovedReason() }.unwrap();
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// The queue of a chain changes with lists of ours still to run on the one before: they are waited
/// for, as the values of the two would tell nothing of each other.
#[test]
fn lists_on_the_queue_before_have_run_when_a_chain_gets_another() {
    let _one = one_software_device();
    let mut state = Chain::default();
    let device = software();
    // SAFETY: plain creation of objects of this test's own.
    let (first, second, gate): (ID3D12CommandQueue, ID3D12CommandQueue, ID3D12Fence) = unsafe {
        let queue = D3D12_COMMAND_QUEUE_DESC::default();
        (
            device.CreateCommandQueue(&queue).unwrap(),
            device.CreateCommandQueue(&queue).unwrap(),
            device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap(),
        )
    };
    state.present_on(Some(first.clone()));
    let fence = state.fence(&device).unwrap();
    // SAFETY: live objects.
    unsafe {
        first.Wait(&gate, 1).unwrap();
        first.Signal(&fence, 1).unwrap();
    }
    state.fenced = 1;
    let (say, said) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            state.present_on(Some(second));
            let _ = say.send(());
        });
        // It cannot come back while the card is held; code that does not wait is back long before.
        let early = said.recv_timeout(Duration::from_millis(200)).is_ok();
        // SAFETY: as above.
        unsafe { gate.Signal(1) }.unwrap();
        assert!(!early, "the lists before were not waited for");
    });
}

fn software() -> ID3D12Device {
    // SAFETY: plain creation.
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
        let adapter: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).unwrap();
        device.unwrap()
    }
}
