// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where the game is done drawing into a depth picture: two methods of Direct3D 12 followed
//! ([`tables`]) once a page is in the world. `ID3D12GraphicsCommandList7::Barrier`, by which every
//! runtime says that a texture goes from drawing to being read, gets the copy right behind it in the
//! same list; `ID3D12CommandQueue::ExecuteCommandLists` says when that list is on its way. The same two
//! say when the game's own picture is done, and the pages are drawn into it ([`scene`]). The phone's
//! screen is taken at its barrier too ([`phone_copy`]).

use std::ffi::c_void;
use std::mem::offset_of;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use romevi_game::image::Image;
use romevi_game::viewport::{self, Eye};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::{IUnknown, Interface};

use super::super::{device::transition, phone_copy, scene};
use super::follow::{Follow, Place, Slot};
use super::shape::Shape;
use super::{WANTED, follow, tables};

/// `Barrier(list, count, groups)` and `ExecuteCommandLists(queue, count, lists)`.
type Barrier = unsafe extern "system" fn(*mut c_void, u32, *const D3D12_BARRIER_GROUP);
type Execute = unsafe extern "system" fn(*mut c_void, u32, *const *mut c_void);

/// The two methods before ours, 0 until followed.
static BARRIER: AtomicUsize = AtomicUsize::new(0);
static EXECUTE: AtomicUsize = AtomicUsize::new(0);
/// Where lists have a table of their own, once followed.
static OWN: OnceLock<tables::Own> = OnceLock::new();
/// Whether following was tried (once a game run).
static TRIED: AtomicBool = AtomicBool::new(false);
/// Whether a list with a copy waits to be submitted.
static PENDING: AtomicBool = AtomicBool::new(false);

/// The subresource index that names all of a texture.
const ALL: u32 = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;

/// Follow the methods of every list and queue of `device`'s kind, once a game run.
///
/// # Safety
/// `device` is live, and the game's own lists are made on the same device.
pub(in crate::pages::compose) unsafe fn install(device: &ID3D12Device) {
    if TRIED.swap(true, Ordering::AcqRel) {
        return;
    }
    // SAFETY: the caller's object.
    if let Err(error) = unsafe { follow_methods(device) } {
        tracing::warn!("pages in the world: the graphics device cannot be followed: {error}");
        super::follow().refused = true;
    }
}

/// # Safety
/// As [`install`].
unsafe fn follow_methods(device: &ID3D12Device) -> Result<(), String> {
    let said = |error: windows::core::Error| error.to_string();
    // SAFETY: a queue and a closed list, made only to read their method tables.
    let (queue, list) = unsafe {
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })
            .map_err(said)?;
        let allocator: ID3D12CommandAllocator = device
            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            .map_err(said)?;
        let list: ID3D12GraphicsCommandList = device
            .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
            .map_err(said)?;
        if let Some(own) = tables::Own::of(list.as_raw()) {
            let _ = OWN.set(own);
        }
        list.Close().map_err(said)?;
        (queue, list)
    };
    let list: ID3D12GraphicsCommandList7 =
        list.cast().map_err(|_| "no enhanced barriers".to_owned())?;
    // SAFETY: live objects and the places of these methods in their tables. The queue first: a copy
    // is recorded only where its list will be heard of.
    unsafe {
        swap(
            queue.as_raw(),
            offset_of!(ID3D12CommandQueue_Vtbl, ExecuteCommandLists),
            &EXECUTE,
            on_execute as *const () as usize,
        )?;
        swap(
            list.as_raw(),
            offset_of!(ID3D12GraphicsCommandList7_Vtbl, Barrier),
            &BARRIER,
            on_barrier as *const () as usize,
        )
    }
}

/// Put `ours` in place of the method at `offset` bytes of `object`'s table, in every table of
/// Direct3D's that names it ([`tables`]); the method goes in `original`.
///
/// # Safety
/// `object` is a live COM object, no open list, whose table has a method of `ours`' kind at
/// `offset`.
unsafe fn swap(
    object: *mut c_void,
    offset: usize,
    original: &AtomicUsize,
    ours: usize,
) -> Result<(), String> {
    // SAFETY: the caller's contract.
    let (method, places) = unsafe { tables::named(object, offset) }?;
    // Before ours goes in, so that a call sees the method there.
    original.store(method, Ordering::Release);
    for place in places {
        // SAFETY: an aligned slot of a table; one pointer-sized write.
        unsafe { romevi_game::callhook::write_slot(place, ours) }
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// What was heard since a page came into the world, for the log's word on why there is no depth.
static HEARD: Mutex<Heard> = Mutex::new(Heard::new());

/// See [`HEARD`].
#[derive(Debug)]
pub(super) struct Heard {
    /// Calls of the method followed.
    pub(super) calls: u64,
    /// Depth pictures taken in or out of drawing.
    drawn: u64,
    /// Those while the game's camera did not read.
    no_camera: u64,
    /// The first few that are not of the world's size, and the size wanted.
    others: Vec<(u64, u32, i32, [u32; 2])>,
}

impl Heard {
    /// The most `others` kept.
    const OTHERS: usize = 8;

    const fn new() -> Self {
        Self {
            calls: 0,
            drawn: 0,
            no_camera: 0,
            others: Vec::new(),
        }
    }

    fn other(&mut self, desc: &D3D12_RESOURCE_DESC, wanted: [u32; 2]) {
        let other = (desc.Width, desc.Height, desc.Format.0, wanted);
        if self.others.len() < Self::OTHERS && !self.others.contains(&other) {
            self.others.push(other);
        }
    }
}

pub(super) fn heard() -> MutexGuard<'static, Heard> {
    HEARD.lock().unwrap_or_else(|e| e.into_inner())
}

/// Every `Barrier` of every list: as asked, then a copy of the world's depth where the game is
/// done drawing into it.
unsafe extern "system" fn on_barrier(
    list: *mut c_void,
    count: u32,
    groups: *const D3D12_BARRIER_GROUP,
) {
    // SAFETY: set before the slot was changed; the method that was there.
    let original: Barrier = unsafe { std::mem::transmute(BARRIER.load(Ordering::Acquire)) };
    // SAFETY: as the caller called it.
    unsafe { original(list, count, groups) };
    let (world, phone) = (WANTED.load(Ordering::Acquire), phone_copy::follows());
    if !(world || phone) || groups.is_null() {
        return;
    }
    heard().calls += u64::from(world);
    // SAFETY: the caller's `count` groups, which the call before took.
    let groups = unsafe { std::slice::from_raw_parts(groups, count as usize) };
    for group in groups {
        if group.Type != D3D12_BARRIER_TYPE_TEXTURE || group.NumBarriers == 0 {
            continue;
        }
        // SAFETY: the group's type says what it points at.
        let barriers = unsafe {
            std::slice::from_raw_parts(group.Anonymous.pTextureBarriers, group.NumBarriers as usize)
        };
        for barrier in barriers {
            // As below: a panic stays here. SAFETY: an open list that has just taken this barrier.
            let phones = phone
                && std::panic::catch_unwind(|| unsafe { phone_copy::ended(list, barrier) })
                    .unwrap_or_default();
            if phones || !world {
                continue;
            }
            if scene::concerns(barrier) {
                // As below: a panic stays here.
                let _ = std::panic::catch_unwind(|| {
                    let eye = Image::get().and_then(viewport::drawn)?;
                    scene::seen(identity(list), barrier, eye);
                    Some(())
                });
                continue;
            }
            let drawing = D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE;
            if barrier.LayoutBefore == drawing || barrier.LayoutAfter == drawing {
                // A panic must not leave through the game's code; the page is without depth.
                let _ = std::panic::catch_unwind(|| {
                    let eye = Image::get().and_then(viewport::drawn);
                    heard().drawn += 1;
                    heard().no_camera += u64::from(eye.is_none());
                    // SAFETY: an open list that has just taken this barrier.
                    eye.map(|eye| unsafe { used(list, barrier, eye) })
                });
            }
        }
    }
}

/// The game took a depth picture in or out of drawing with `barrier`, in a frame seen from `eye`.
///
/// # Safety
/// `list` is a live, open `ID3D12GraphicsCommandList7` that has just taken `barrier`.
pub(super) unsafe fn used(list: *mut c_void, barrier: &D3D12_TEXTURE_BARRIER, eye: Eye) {
    let Some(resource) = barrier.pResource.as_ref() else {
        return;
    };
    // SAFETY: a live resource's description.
    let desc = unsafe { resource.GetDesc() };
    let Some(shape) = Shape::of(&desc, eye.size) else {
        heard().other(&desc, eye.size);
        return;
    };
    let mut follow = follow();
    let address = resource.as_raw() as usize;
    follow.count(address);
    if follow.main != Some(address) || !readable(barrier) {
        return;
    }
    // SAFETY: the caller's list.
    let Some(list) = (unsafe { ID3D12GraphicsCommandList7::from_raw_borrowed(&list) }) else {
        return;
    };
    // SAFETY: the caller's contract; the picture is in the layout the barrier left it in.
    if let Err(error) = unsafe { copy(&mut follow, list, barrier, (resource, shape), eye) } {
        static TOLD: AtomicBool = AtomicBool::new(false);
        if !TOLD.swap(true, Ordering::AcqRel) {
            tracing::warn!("pages in the world: the game's depth was not copied: {error}");
        }
    }
}

/// Whether the depth itself can be copied right behind `barrier`: its first plane is one of the
/// parts named, it is no longer drawn into, and what comes next in the list may read it.
fn readable(barrier: &D3D12_TEXTURE_BARRIER) -> bool {
    let parts = &barrier.Subresources;
    let depth_named = if parts.NumMipLevels == 0 {
        matches!(parts.IndexOrFirstMipLevel, 0 | ALL)
    } else {
        parts.IndexOrFirstMipLevel == 0 && parts.FirstArraySlice == 0 && parts.FirstPlane == 0
    };
    depth_named
        && barrier.LayoutAfter != D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE
        && barrier.LayoutAfter != D3D12_BARRIER_LAYOUT_UNDEFINED
        && barrier.SyncAfter != D3D12_BARRIER_SYNC_NONE
        && barrier.AccessAfter != D3D12_BARRIER_ACCESS_NO_ACCESS
}

/// Record the copy of `source` into a slot, and leave `source` as `barrier` left it.
///
/// # Safety
/// As [`used`].
unsafe fn copy(
    follow: &mut Follow,
    list: &ID3D12GraphicsCommandList7,
    barrier: &D3D12_TEXTURE_BARRIER,
    (source, shape): (&ID3D12Resource, Shape),
    eye: Eye,
) -> windows::core::Result<()> {
    if follow.shape != Some(shape) {
        follow.let_go();
        follow.shape = Some(shape);
    }
    let slot = match follow.slot_for(&eye) {
        Some(Place::Kept(slot)) => slot,
        Some(Place::New) => {
            // SAFETY: a live resource of the game's device.
            let texture = unsafe { texture_like(source, shape) }?;
            follow.slots.push(Slot {
                texture,
                eye: None,
                written: 0,
            });
            follow.slots.len() - 1
        }
        // Every slot waits for a list: this copy is left out.
        None => return Ok(()),
    };
    let to = &follow.slots[slot].texture;
    let part = |texture: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: a borrowed pointer; the location never releases it.
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            SubresourceIndex: 0,
        },
    };
    // SAFETY: an open list; `source` goes from the state the game's barrier gave it to one a copy
    // reads and back; ours rests in the common state, which every list leaves it in.
    unsafe {
        turn(list, barrier, true);
        list.ResourceBarrier(&[transition(
            to,
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_STATE_COPY_DEST,
        )]);
        list.CopyTextureRegion(&part(to), 0, 0, 0, &part(source), None);
        list.ResourceBarrier(&[transition(
            to,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_COMMON,
        )]);
        turn(list, barrier, false);
    }
    follow.recorded(identity(list.as_raw()), slot, eye);
    PENDING.store(true, Ordering::Release);
    Ok(())
}

/// Take the parts `barrier` named from where it left them to being copied (`to_copy`), or back.
///
/// # Safety
/// As [`used`].
pub(in crate::pages::compose) unsafe fn turn(
    list: &ID3D12GraphicsCommandList7,
    barrier: &D3D12_TEXTURE_BARRIER,
    to_copy: bool,
) {
    let after = (barrier.SyncAfter, barrier.AccessAfter, barrier.LayoutAfter);
    let copied = (
        D3D12_BARRIER_SYNC_COPY,
        D3D12_BARRIER_ACCESS_COPY_SOURCE,
        D3D12_BARRIER_LAYOUT_COPY_SOURCE,
    );
    let (from, to) = if to_copy {
        (after, copied)
    } else {
        (copied, after)
    };
    let ours = D3D12_TEXTURE_BARRIER {
        SyncBefore: from.0,
        SyncAfter: to.0,
        AccessBefore: from.1,
        AccessAfter: to.1,
        LayoutBefore: from.2,
        LayoutAfter: to.2,
        // SAFETY: a borrowed pointer; the barrier never releases it.
        pResource: unsafe { std::mem::transmute_copy(&barrier.pResource) },
        Subresources: barrier.Subresources,
        Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
    };
    // SAFETY: the caller's contract.
    unsafe { plain_barrier(list, &ours) };
}

/// Record `barrier` with the method before ours: nothing here follows it.
///
/// # Safety
/// `list` is open, its methods are followed ([`install`]), and `barrier` is right for it.
pub(in crate::pages::compose) unsafe fn plain_barrier(
    list: &ID3D12GraphicsCommandList7,
    barrier: &D3D12_TEXTURE_BARRIER,
) {
    let group = D3D12_BARRIER_GROUP {
        Type: D3D12_BARRIER_TYPE_TEXTURE,
        NumBarriers: 1,
        Anonymous: D3D12_BARRIER_GROUP_0 {
            pTextureBarriers: barrier,
        },
    };
    let original = BARRIER.load(Ordering::Acquire);
    // SAFETY: the method before ours, called as on any list; the group lives through the call.
    unsafe {
        let original: Barrier = std::mem::transmute(original);
        original(list.as_raw(), 1, &group);
    }
}

/// A texture for copies of `source`, at rest in the common state.
///
/// # Safety
/// `source` is a live resource.
unsafe fn texture_like(
    source: &ID3D12Resource,
    shape: Shape,
) -> windows::core::Result<ID3D12Resource> {
    let mut device: Option<ID3D12Device> = None;
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: plain creation of a texture on the source's device.
    unsafe {
        source.GetDevice(&mut device)?;
        device
            .ok_or_else(windows::core::Error::empty)?
            .CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_DEFAULT,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: shape.width,
                    Height: shape.height,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: shape.family.copied,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    // As the game's: a depth picture is copied only into another.
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COMMON,
                None,
                &mut made,
            )?;
    }
    made.ok_or_else(windows::core::Error::empty)
}

/// Every submission: as asked, with the pages in the world between two of its lists where they
/// belong; then the copies in its lists are there.
unsafe extern "system" fn on_execute(queue: *mut c_void, count: u32, lists: *const *mut c_void) {
    // SAFETY: set before the slot was changed; the method that was there.
    let original: Execute = unsafe { std::mem::transmute(EXECUTE.load(Ordering::Acquire)) };
    if let Some(own) = OWN.get().filter(|_| !lists.is_null()) {
        let method = BARRIER.load(Ordering::Acquire);
        let ours = on_barrier as *const () as usize;
        let offset = offset_of!(ID3D12GraphicsCommandList7_Vtbl, Barrier);
        // SAFETY: the caller's `count` lists, closed; 0 is before the method is known.
        for list in unsafe { std::slice::from_raw_parts(lists, count as usize) } {
            if method != 0 && !list.is_null() {
                // SAFETY: a live list the game opens again only after this submission.
                unsafe { own.follow(*list, offset, method, ours) };
            }
        }
    }
    let whole = if lists.is_null() {
        &[][..]
    } else {
        // SAFETY: the caller's `count` lists.
        unsafe { std::slice::from_raw_parts(lists, count as usize) }
    };
    // Named before the call: a list may be gone once it is submitted.
    let named: Vec<usize> = if PENDING.load(Ordering::Acquire) || scene::waits() {
        whole.iter().map(|list| identity(*list)).collect()
    } else {
        Vec::new()
    };
    let submit = |lists: &[*mut c_void], named: &[usize]| {
        if !lists.is_empty() {
            // SAFETY: lists of the caller's, in their order.
            unsafe { original(queue, lists.len() as u32, lists.as_ptr()) };
        }
        if !named.is_empty() {
            let mut follow = follow();
            named.iter().for_each(|list| follow.submitted(*list));
            PENDING.store(!follow.pending.is_empty(), Ordering::Release);
        }
    };
    if whole.is_empty() {
        // SAFETY: as the caller called it.
        return unsafe { original(queue, count, lists) };
    }
    let rest = with_pages(queue, &named, |upto| {
        submit(&whole[..upto], &named[..upto.min(named.len())])
    });
    submit(&whole[rest..], &named[rest.min(named.len())..]);
}

/// Submit the pages in the world where one of the lists `named`, about to go to `queue`, leaves
/// the game's picture done ([`scene`]); `submit` sends as many of the lists as it is told first,
/// since what the pages are compared with may be in them. How many it sent.
fn with_pages(queue: *mut c_void, named: &[usize], submit: impl FnOnce(usize)) -> usize {
    if named.is_empty() {
        return 0;
    }
    // SAFETY: the caller's live queue.
    let Some(queue) = (unsafe { ID3D12CommandQueue::from_raw_borrowed(&queue) }) else {
        return 0;
    };
    // SAFETY: as above.
    if unsafe { queue.GetDesc() }.Type != D3D12_COMMAND_LIST_TYPE_DIRECT {
        return 0;
    }
    let Some((at, place)) = scene::done_after(named) else {
        return 0;
    };
    submit(at + 1);
    // A panic must not leave through the game's code; the frame is without pages.
    let pages = std::panic::catch_unwind(|| scene::record(&place)).unwrap_or_default();
    if let Some(pages) = pages {
        // SAFETY: as in [`on_execute`]; a closed list of ours, for a queue that takes such.
        unsafe {
            let original: Execute = std::mem::transmute(EXECUTE.load(Ordering::Acquire));
            original(queue.as_raw(), 1, [pages.as_raw()].as_ptr());
        }
        scene::submitted(queue);
    }
    at + 1
}

/// What a COM object is told by, whichever of its interfaces `object` is; 0 for none.
fn identity(object: *mut c_void) -> usize {
    // SAFETY: a live COM object, borrowed for the call.
    unsafe { IUnknown::from_raw_borrowed(&object) }
        .and_then(|object| object.cast::<IUnknown>().ok())
        .map_or(0, |object| object.as_raw() as usize)
}
