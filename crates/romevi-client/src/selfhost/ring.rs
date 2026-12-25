// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One frame of the game's swap chain (`present.rs`), before it is presented: the input poll
//! (`window::poll`), then, only when something of ROME VI's shows, one command list of ours on the
//! chain's own queue (a few allocators in turn, and a fence of ours). It takes the back buffer from
//! present to render target, draws as `romevi_present_v1` would (`crate::pages::compose`) and takes
//! it back. Nothing at all happens on the graphics card when nothing shows.
//!
//! **No frame is left out because the graphics card is behind.** With frame generation each of the
//! game's frames is two or more of ours, and DXGI itself lets several wait to be shown, so as many
//! lists are made as are on their way; only at [`MOST_SLOTS`] is the oldest waited for.
//!
//! **Nothing is let go while the graphics card may still use it.** A list and what it reads stay
//! until the fence behind it has passed. Another swap chain, queue or device is another line of
//! work, whose fence says nothing of the one before: that one's lists are waited for first. What a
//! card that does not answer still holds is kept for good.
//!
//! On an HDR10 output the pages are drawn at the paper white: `ROMEVI_PAPER_WHITE`, else the
//! runtime's variable, else its settings file's, else the runtime's own default.

use std::collections::{BTreeMap, VecDeque};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{IUnknown, Interface};

use super::os;
use crate::platform::{host, settings};

/// The most frames of ours on their way at once: DXGI lets three wait unless a program asks for
/// more, and the card works on others. Past it the oldest is waited for, as a present would. What
/// the frames use in turn (`compose`'s rings of views) is counted for this many.
const MOST_SLOTS: usize = 8;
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
    /// The lists, the one used longest ago first.
    ring: VecDeque<Slot>,
    fence: Option<ID3D12Fence>,
    fenced: u64,
    /// The device the ring was made on.
    device: usize,
}

/// The swap chains seen, by address.
struct Chains {
    all: BTreeMap<usize, Chain>,
    /// The one drawn on last. What is drawn (`compose`'s pictures) is one for all of them.
    last: usize,
}

impl Chains {
    fn of(&mut self, chain: usize) -> &mut Chain {
        self.all.entry(chain).or_default()
    }

    /// `chain`, to draw on now. Another than the last time: that one's lists have run then, so no
    /// queue reads a picture that another writes.
    fn chain_to_draw(&mut self, chain: usize) -> &mut Chain {
        let before = std::mem::replace(&mut self.last, chain);
        if before != chain
            && let Some(before) = self.all.get_mut(&before)
        {
            before.finished();
        }
        self.of(chain)
    }
}

// SAFETY: Direct3D 12 objects are free-threaded; the rest is plain data behind the mutex.
unsafe impl Send for Chain {}

static CHAINS: Mutex<Chains> = Mutex::new(Chains {
    all: BTreeMap::new(),
    last: 0,
});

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
    chains.of(chain).present_on(queue);
}

/// Whether the swap chain presents in HDR10 now.
pub(super) fn hdr(chain: usize, hdr: bool) {
    let mut chains = CHAINS.lock().unwrap_or_else(|e| e.into_inner());
    chains.of(chain).hdr = hdr;
}

/// One frame of `chain` (a borrowed swap chain), before it is presented.
pub(super) fn frame(chain: *mut c_void) {
    super::window::poll();
    if let Err(error) = draw(chain) {
        crate::pages::compose::missed();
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
    let state = chains.chain_to_draw(raw as usize);
    let Some((queue, device)) = state.device(&chain)? else {
        crate::pages::compose::missed();
        return Ok(());
    };
    state.draw(&queue, &device, &Frame::of(&chain, &desc)?)
}

/// The back buffer about to be presented, in the present state.
struct Frame {
    back: ID3D12Resource,
    format: DXGI_FORMAT,
    width: u32,
    height: u32,
}

impl Frame {
    /// The one `chain` presents next.
    fn of(chain: &IDXGISwapChain3, desc: &DXGI_SWAP_CHAIN_DESC1) -> windows::core::Result<Self> {
        Ok(Self {
            // SAFETY: plain queries on a live swap chain.
            back: unsafe { chain.GetBuffer(chain.GetCurrentBackBufferIndex()) }?,
            format: desc.Format,
            width: desc.Width,
            height: desc.Height,
        })
    }
}

impl Chain {
    /// It presents on `queue` from now on: a new swap chain, maybe at the address of one that is
    /// gone. The lists on the queue before have run first: `queue`'s own signals would pass the
    /// fence before them.
    fn present_on(&mut self, queue: Option<ID3D12CommandQueue>) {
        if self.queue != queue {
            self.finished();
        }
        self.queue = queue;
    }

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

    /// Draw into `frame` with a list the graphics card is done with, and run it on `queue`.
    fn draw(
        &mut self,
        queue: &ID3D12CommandQueue,
        device: &ID3D12Device,
        frame: &Frame,
    ) -> windows::core::Result<()> {
        let fence = self.fence(device)?;
        let mut slot = self.free_slot(device, &fence)?;
        let drawn = self.record(&mut slot, (queue, &fence), device, frame);
        // Back in the ring even when it failed: what it keeps may still be read.
        self.ring.push_back(slot);
        drawn
    }

    /// The fence of our lists; made again, with no list, on another device.
    fn fence(&mut self, device: &ID3D12Device) -> windows::core::Result<ID3D12Fence> {
        let made_on = device.as_raw() as usize;
        if let Some(fence) = self.fence.as_ref().filter(|_| self.device == made_on) {
            return Ok(fence.clone());
        }
        // SAFETY: a plain call on a live device.
        let fence: ID3D12Fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }?;
        let done = self.finished();
        for slot in self.ring.drain(..).filter(|slot| slot.value > done) {
            // The card may still run it: never let go.
            std::mem::forget(slot);
        }
        self.fence = Some(fence.clone());
        self.fenced = 0;
        self.device = made_on;
        Ok(fence)
    }

    /// A list the graphics card is done with, taken out of the ring: the one used longest ago, or
    /// a new one while that is still to run, or once there are [`MOST_SLOTS`] that one waited for.
    /// What the finished ones kept is let go, so that it can be used again.
    fn free_slot(
        &mut self,
        device: &ID3D12Device,
        fence: &ID3D12Fence,
    ) -> windows::core::Result<Slot> {
        // SAFETY: a plain query on our fence.
        let done = unsafe { fence.GetCompletedValue() };
        let mut behind = 0;
        for slot in &mut self.ring {
            if slot.value <= done {
                slot.kept.clear();
            } else {
                behind += 1;
            }
        }
        crate::pages::compose::behind(behind);
        if (behind < self.ring.len() || behind >= MOST_SLOTS)
            && let Some(mut slot) = self.ring.pop_front()
        {
            if slot.value > done && !wait(fence, slot.value) {
                self.ring.push_front(slot);
                return Err(DXGI_ERROR_WAIT_TIMEOUT.into());
            }
            slot.kept.clear();
            return Ok(slot);
        }
        Slot::new(device)
    }

    /// Draw into `frame` with `slot`'s list, run it on `queue` and signal `fence` behind it.
    fn record(
        &mut self,
        slot: &mut Slot,
        (queue, fence): (&ID3D12CommandQueue, &ID3D12Fence),
        device: &ID3D12Device,
        frame: &Frame,
    ) -> windows::core::Result<()> {
        let color = u32::from(self.hdr && frame.format == DXGI_FORMAT_R10G10B10A2_UNORM);
        // SAFETY: plain Direct3D 12 calls on live objects; the list is ours and not in use, closed
        // and run on the swap chain's own queue before the present it precedes; what it reads is
        // kept in the slot until the fence passes.
        unsafe {
            slot.allocator.Reset()?;
            slot.list.Reset(&slot.allocator, None)?;
            slot.list
                .ResourceBarrier(&[crate::pages::compose::transition(
                    &frame.back,
                    D3D12_RESOURCE_STATE_PRESENT,
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                )]);
            let present = crate::pages::compose::Present {
                size: size_of::<crate::pages::compose::Present>() as u32,
                version: 1,
                device: device.as_raw(),
                list: slot.list.as_raw(),
                target: frame.back.as_raw(),
                format: frame.format.0 as u32,
                width: frame.width,
                height: frame.height,
                color,
                paper_white: paper_white(),
                keep: Some(keep),
                keep_context: (&raw mut slot.kept).cast(),
            };
            crate::pages::compose::present(&present);
            slot.list
                .ResourceBarrier(&[crate::pages::compose::transition(
                    &frame.back,
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                    D3D12_RESOURCE_STATE_PRESENT,
                )]);
            slot.list.Close()?;
            queue.ExecuteCommandLists(&[Some(slot.list.cast::<ID3D12CommandList>()?)]);
            // Before the signal: a list whose signal fails counts as one that still runs.
            self.fenced += 1;
            slot.value = self.fenced;
            queue.Signal(fence, slot.value)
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
    if let Some(state) = chains.all.get_mut(&chain) {
        state.finished();
    }
}

impl Chain {
    /// Wait for every list of ours, at most [`SETTLE_MS`], and let go of what those that have run
    /// read. The fence's value then.
    fn finished(&mut self) -> u64 {
        let Some(fence) = &self.fence else {
            return 0;
        };
        // SAFETY: a plain query on our fence.
        let value = || unsafe { fence.GetCompletedValue() };
        if value() < self.fenced && !wait(fence, self.fenced) {
            tracing::warn!("pages: the graphics card did not finish their frames in time");
        }
        let done = value();
        for slot in self.ring.iter_mut().filter(|slot| slot.value <= done) {
            slot.kept.clear();
        }
        done
    }
}

/// Wait until `fence` passes `value`, at most [`SETTLE_MS`]: whether it did.
fn wait(fence: &ID3D12Fence, value: u64) -> bool {
    // SAFETY: plain calls on a live fence; the event is ours and closed at the end.
    unsafe {
        let event = os::CreateEventW(std::ptr::null(), 0, 0, std::ptr::null());
        if event.is_null() {
            return false;
        }
        let event = windows::Win32::Foundation::HANDLE(event);
        let passed = fence.SetEventOnCompletion(value, event).is_ok()
            && os::WaitForSingleObject(event.0, SETTLE_MS) == 0;
        let _ = windows::Win32::Foundation::CloseHandle(event);
        passed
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
    fn a_list_that_has_run_is_used_again_and_the_back_buffer_is_given_back() {
        const FRAMES: usize = 6;
        let _one = crate::pages::compose::FRAME_COUNT
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _one = crate::pages::compose::one_software_device();
        let (mut state, device, chain) = software_chain();
        // SAFETY: plain calls on objects of the test's own.
        let desc = unsafe { chain.GetDesc1() }.unwrap();
        let (queue, found) = state.device(&chain).unwrap().unwrap();
        assert_eq!(found.as_raw(), device.as_raw());
        for _ in 0..FRAMES {
            let frame = Frame::of(&chain, &desc).unwrap();
            state.draw(&queue, &device, &frame).unwrap();
            // SAFETY: as above; a back buffer not in the present state would remove the device.
            unsafe { chain.Present(0, DXGI_PRESENT(0)) }.ok().unwrap();
            state.finished();
        }
        assert_eq!((state.ring.len(), state.fenced), (1, FRAMES as u64));
        // SAFETY: a plain query.
        unsafe { device.GetDeviceRemovedReason() }.unwrap();
    }
}

#[cfg(test)]
#[path = "ring_tests.rs"]
mod behind_tests;

#[cfg(test)]
#[path = "ring_card_tests.rs"]
mod card_tests;
