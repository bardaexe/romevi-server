// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One frame of the game's swap chain (`present.rs`), before it is presented: the input poll
//! (`window::poll`), then, only when something of ROME VI's shows, one command list of ours on the
//! chain's own queue (a few allocators in turn, and a fence of ours). It takes the back buffer from
//! present to render target, draws as `romevi_present_v1` would (`crate::pages::compose`) and takes
//! it back. Nothing at all happens on the graphics card when nothing shows.
//!
//! On an HDR10 output the pages are drawn at the paper white: `ROMEVI_PAPER_WHITE`, else the
//! runtime's variable, else its settings file's, else the runtime's own default.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{IUnknown, Interface};

use super::os;
use crate::platform::{host, settings};

/// Frames of ours in flight before one is skipped rather than waited for.
const RING: usize = 3;
/// The longest wait for them before the chain's buffers change, in milliseconds.
const SETTLE_MS: u32 = 2000;

/// One command list of ours, and what it keeps alive until the GPU has run it.
struct Slot {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    /// The fence value its last use signalled.
    value: u64,
    kept: Vec<IUnknown>,
}

/// What is kept per swap chain.
#[derive(Default)]
struct Chain {
    queue: Option<ID3D12CommandQueue>,
    hdr: bool,
    ring: Vec<Slot>,
    next: usize,
    fence: Option<ID3D12Fence>,
    fenced: u64,
    /// The device the ring was made on.
    device: usize,
}

// SAFETY: Direct3D 12 objects are free-threaded; the rest is plain data behind the mutex.
unsafe impl Send for Chain {}

static CHAINS: Mutex<BTreeMap<usize, Chain>> = Mutex::new(BTreeMap::new());

/// The paper white ROME VI's own setting says, before the runtime's.
const OWN_PAPER_WHITE: &str = "ROMEVI_PAPER_WHITE";
/// The bounds of the paper white, in nits.
const PAPER_WHITE_RANGE: (f32, f32) = (80.0, 1000.0);

/// The paper white in nits, read once.
fn paper_white() -> f32 {
    static WHITE: OnceLock<f32> = OnceLock::new();
    *WHITE.get_or_init(|| {
        let runtime = host::runtime();
        let white = &runtime.paper_white;
        let file = || {
            let folder = settings::path(&runtime.folders.data)?;
            let path = runtime
                .settings
                .file
                .iter()
                .fold(folder, |at, part| at.join(part));
            paper_white_in(&std::fs::read_to_string(path).ok()?, &white.key)
        };
        [OWN_PAPER_WHITE, &white.variable]
            .iter()
            .find_map(|name| settings::text(name)?.trim().parse().ok())
            .or_else(file)
            .filter(|nits: &f32| nits.is_finite())
            .map_or(f32::from(white.default), |nits| {
                nits.clamp(PAPER_WHITE_RANGE.0, PAPER_WHITE_RANGE.1)
            })
    })
}

/// The paper white in the runtime's settings file (`<key> = 200`); none for `default`.
fn paper_white_in(text: &str, key: &str) -> Option<f32> {
    text.lines().find_map(|line| {
        let (named, value) = line.split_once('=')?;
        named
            .trim()
            .eq_ignore_ascii_case(key)
            .then(|| value.trim().parse().ok())
            .flatten()
    })
}

unsafe extern "C" fn keep(context: *mut c_void, object: *mut c_void) {
    if context.is_null() {
        return;
    }
    // SAFETY: `context` is the slot's list for this call; `object` a live COM object of which
    // a reference of our own is taken.
    let (kept, object) = unsafe {
        (
            &mut *context.cast::<Vec<IUnknown>>(),
            IUnknown::from_raw_borrowed(&object),
        )
    };
    if let Some(object) = object {
        kept.push(object.clone());
    }
}

/// The queue a new swap chain presents on, when it is a Direct3D 12 one.
pub(super) fn queue(chain: usize, queue: Option<ID3D12CommandQueue>) {
    let mut chains = CHAINS.lock().unwrap_or_else(|e| e.into_inner());
    chains.entry(chain).or_default().queue = queue;
}

/// Whether the swap chain presents in HDR10 now.
pub(super) fn hdr(chain: usize, hdr: bool) {
    let mut chains = CHAINS.lock().unwrap_or_else(|e| e.into_inner());
    chains.entry(chain).or_default().hdr = hdr;
}

/// One frame of `chain` (a borrowed swap chain), before it is presented.
pub(super) fn frame(chain: *mut c_void) {
    super::window::poll();
    if let Err(error) = draw(chain) {
        static TOLD: AtomicBool = AtomicBool::new(false);
        if !TOLD.swap(true, Ordering::AcqRel) {
            tracing::warn!("pages: a frame was not drawn: {error}");
        }
    }
}

fn draw(raw: *mut c_void) -> windows::core::Result<()> {
    // SAFETY: the swap chain the caller is presenting, borrowed for the call.
    let Some(chain) = (unsafe { IDXGISwapChain::from_raw_borrowed(&raw) }) else {
        return Ok(());
    };
    let chain: IDXGISwapChain3 = chain.cast()?;
    // SAFETY: a plain query on a live swap chain.
    let desc = unsafe { chain.GetDesc1() }?;
    if !crate::pages::compose::wanted(desc.Width, desc.Height) {
        crate::pages::compose::skip();
        return Ok(());
    }
    let mut chains = CHAINS.lock().unwrap_or_else(|e| e.into_inner());
    let state = chains.entry(raw as usize).or_default();
    let Some((queue, device)) = state.device(&chain)? else {
        crate::pages::compose::skip();
        return Ok(());
    };
    match state.free_slot(&device)? {
        Some(index) => state.record(index, &queue, &device, &chain, &desc),
        None => {
            crate::pages::compose::skip();
            Ok(())
        }
    }
}

impl Chain {
    /// The queue the chain presents on and its device; none for a chain that is not Direct3D 12's.
    fn device(
        &mut self,
        chain: &IDXGISwapChain3,
    ) -> windows::core::Result<Option<(ID3D12CommandQueue, ID3D12Device)>> {
        if self.queue.is_none() {
            // A swap chain made before the factory was watched: Direct3D 12 gives its queue.
            // SAFETY: a plain query on a live swap chain.
            self.queue = unsafe { chain.GetDevice::<ID3D12CommandQueue>() }.ok();
        }
        let Some(queue) = self.queue.clone() else {
            return Ok(None);
        };
        let mut device: Option<ID3D12Device> = None;
        // SAFETY: a plain query on a live queue.
        unsafe { queue.GetDevice(&mut device) }?;
        Ok(device.map(|device| (queue, device)))
    }

    /// A list the graphics card is done with, the ring made on `device` as it is needed; none
    /// while the card is [`RING`] of our frames behind: the frame is skipped rather than waited for.
    fn free_slot(&mut self, device: &ID3D12Device) -> windows::core::Result<Option<usize>> {
        let fence = match &self.fence {
            Some(fence) if self.device == device.as_raw() as usize => fence.clone(),
            _ => {
                // SAFETY: a plain call on a live device.
                let fence: ID3D12Fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }?;
                self.ring.clear();
                self.fence = Some(fence.clone());
                self.fenced = 0;
                self.device = device.as_raw() as usize;
                fence
            }
        };
        if self.ring.len() < RING {
            self.ring.push(Slot::new(device)?);
            self.next = self.ring.len() - 1;
        }
        let index = self.next % self.ring.len();
        // SAFETY: a plain query on our fence.
        if unsafe { fence.GetCompletedValue() } < self.ring[index].value {
            return Ok(None);
        }
        self.next = self.next.wrapping_add(1);
        Ok(Some(index))
    }

    /// Draw into the chain's current back buffer with list `index`, and run it on `queue`.
    fn record(
        &mut self,
        index: usize,
        queue: &ID3D12CommandQueue,
        device: &ID3D12Device,
        chain: &IDXGISwapChain3,
        desc: &DXGI_SWAP_CHAIN_DESC1,
    ) -> windows::core::Result<()> {
        let Some(fence) = self.fence.clone() else {
            return Ok(());
        };
        let color = u32::from(self.hdr && desc.Format == DXGI_FORMAT_R10G10B10A2_UNORM);
        let slot = &mut self.ring[index];
        slot.kept.clear();
        // SAFETY: plain Direct3D 12 calls on live objects; the list is ours and not in use, closed
        // and run on the swap chain's own queue before the present it precedes; what it reads is
        // kept in the slot until the fence passes.
        unsafe {
            let back: ID3D12Resource = chain.GetBuffer(chain.GetCurrentBackBufferIndex())?;
            slot.allocator.Reset()?;
            slot.list.Reset(&slot.allocator, None)?;
            slot.list
                .ResourceBarrier(&[crate::pages::compose::transition(
                    &back,
                    D3D12_RESOURCE_STATE_PRESENT,
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                )]);
            let present = crate::pages::compose::Present {
                size: size_of::<crate::pages::compose::Present>() as u32,
                version: 1,
                device: device.as_raw(),
                list: slot.list.as_raw(),
                target: back.as_raw(),
                format: desc.Format.0 as u32,
                width: desc.Width,
                height: desc.Height,
                color,
                paper_white: paper_white(),
                keep: Some(keep),
                keep_context: (&raw mut slot.kept).cast(),
            };
            crate::pages::compose::present(&present);
            slot.list
                .ResourceBarrier(&[crate::pages::compose::transition(
                    &back,
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                    D3D12_RESOURCE_STATE_PRESENT,
                )]);
            slot.list.Close()?;
            queue.ExecuteCommandLists(&[Some(slot.list.cast::<ID3D12CommandList>()?)]);
            self.fenced += 1;
            slot.value = self.fenced;
            queue.Signal(&fence, slot.value)
        }
    }
}

impl Slot {
    fn new(device: &ID3D12Device) -> windows::core::Result<Self> {
        // SAFETY: plain calls on a live device; the new list is closed at once.
        unsafe {
            let allocator: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
            list.Close()?;
            Ok(Self {
                allocator,
                list,
                value: 0,
                kept: Vec::new(),
            })
        }
    }
}

/// Wait until the graphics card has run every list of ours on `chain` (before its buffers change).
pub(super) fn settle(chain: usize) {
    let mut chains = CHAINS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(state) = chains.get_mut(&chain) {
        state.finished();
    }
}

impl Chain {
    /// Wait for every list of ours, at most [`SETTLE_MS`], and let go of what they read.
    fn finished(&mut self) {
        if let Some(fence) = &self.fence {
            // SAFETY: a plain query on our fence.
            if unsafe { fence.GetCompletedValue() } < self.fenced {
                wait(fence, self.fenced);
            }
        }
        for slot in &mut self.ring {
            slot.kept.clear();
        }
    }
}

/// Wait until `fence` passes `value`, at most [`SETTLE_MS`].
fn wait(fence: &ID3D12Fence, value: u64) {
    // SAFETY: plain calls on a live fence; the event is ours and closed at the end.
    unsafe {
        let event = os::CreateEventW(std::ptr::null(), 0, 0, std::ptr::null());
        if event.is_null() {
            return;
        }
        let event = windows::Win32::Foundation::HANDLE(event);
        if fence.SetEventOnCompletion(value, event).is_ok() {
            os::WaitForSingleObject(event.0, SETTLE_MS);
        }
        let _ = windows::Win32::Foundation::CloseHandle(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_paper_white_is_read_from_the_runtimes_settings() {
        let file = "; comment\nhdr = on\nwhite = 203\n";
        assert_eq!(paper_white_in(file, "white"), Some(203.0));
        assert_eq!(paper_white_in("white = default", "white"), None);
        assert_eq!(paper_white_in("hdr = on", "white"), None);
        // Whatever this PC says, it is in range.
        assert!((PAPER_WHITE_RANGE.0..=PAPER_WHITE_RANGE.1).contains(&paper_white()));
    }

    /// A swap chain on Direct3D 12's software device (WARP), on a window that is never shown.
    fn software_chain() -> (Chain, ID3D12Device, IDXGISwapChain3) {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WS_OVERLAPPED};
        use windows::core::w;
        const WIDTH: u32 = 64;
        const HEIGHT: u32 = 32;
        // SAFETY: plain calls on objects of the test's own.
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).unwrap();
            let device = device.unwrap();
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())
                .unwrap();
            let window = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("romevi ring test"),
                WS_OVERLAPPED,
                0,
                0,
                WIDTH as i32,
                HEIGHT as i32,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: WIDTH,
                Height: HEIGHT,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            let chain = factory
                .CreateSwapChainForHwnd(&queue, window, &desc, None, None)
                .unwrap();
            let state = Chain {
                queue: Some(queue),
                ..Chain::default()
            };
            (state, device, chain.cast().unwrap())
        }
    }

    #[test]
    fn frames_are_drawn_in_turn_with_a_few_lists_and_the_back_buffer_is_given_back() {
        /// More frames than lists, so each list is used again.
        const FRAMES: usize = RING * 2;
        let _one = crate::pages::compose::FRAME_COUNT
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _one = crate::pages::compose::one_software_device();
        let (mut state, device, chain) = software_chain();
        // SAFETY: plain calls on objects of the test's own.
        let desc = unsafe { chain.GetDesc1() }.unwrap();
        let (queue, found) = state.device(&chain).unwrap().unwrap();
        assert_eq!(found.as_raw(), device.as_raw());
        let mut used = Vec::new();
        for _ in 0..FRAMES {
            let index = state.free_slot(&device).unwrap().unwrap();
            state.record(index, &queue, &device, &chain, &desc).unwrap();
            used.push(index);
            // SAFETY: as above; a back buffer not in the present state would remove the device.
            unsafe { chain.Present(0, DXGI_PRESENT(0)) }.ok().unwrap();
            state.finished();
        }
        assert_eq!(state.ring.len(), RING);
        assert_eq!(used, [0, 1, 2, 0, 1, 2]);
        // SAFETY: a plain query.
        unsafe { device.GetDeviceRemovedReason() }.unwrap();
    }
}
