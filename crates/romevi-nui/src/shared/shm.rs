// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The picture, in memory the host and the game share.
//!
//! One writer (the host), one reader (the game). The memory holds three pictures: the host
//! writes the next one into the slot that is neither the latest nor the one before it, then
//! makes it the latest. So the game copying the latest picture is not written over while it
//! copies, unless its copy outlasts two of the host's pictures. A slot's sequence is odd while
//! the host writes it and grows with every picture: the reader reads, then checks the sequence
//! did not move.
//!
//! Pixels are BGRA, 8 bits each, colour premultiplied by alpha, rows top to bottom.
//!
//! The screen's memory holds pictures up to 4K ([`Shared::create`]); a page drawn into the world
//! (a view of its own) has memory for pictures of its own size ([`Shared::create_sized`]), and
//! the header says that size, so the side that is handed the memory maps all of it and no more.
//!
//! The overlay's memory ([`crate::social`]) is made by neither: it has a name
//! ([`Shared::create_named`]), by which the game opens it to read alone ([`Shared::open`]). Its
//! header also carries the little the overlay's host asks of the game: the cursor's shape and
//! that it wants to close; and each of its pictures says what it is of ([`Picture::state`]).
//!
//! Every picture says when it was begun ([`Picture::begun`]) and which part of it differs from the
//! one before ([`Shared::changed_since`]), so a reader that has that one copies no more. And the
//! host says whether it wants to hear of the frames the game presents ([`Shared::want_frames`]),
//! which it does while something on its pages moves (`crate::pace`).
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP, FILE_MAP_ALL_ACCESS, FILE_MAP_READ, MEMORY_BASIC_INFORMATION,
    MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
    VirtualQuery,
};
use windows::core::PCWSTR;

pub use clock::clock;
pub use part::{Part, shows};

/// The largest picture: 4K.
pub const MAX_WIDTH: u32 = 3840;
pub const MAX_HEIGHT: u32 = 2160;
/// "RNU3": three pictures. A host and a game that disagree on the layout refuse each other.
const MAGIC: u32 = 0x3355_4e52;
const SLOTS: usize = 3;
/// A pixel's bytes: blue, green, red, alpha.
const BYTES_PER_PIXEL: usize = 4;
/// The header, then each slot's pixels (page-aligned).
const HEADER: usize = 4096;
const CAPACITY: usize = MAX_WIDTH as usize * MAX_HEIGHT as usize * BYTES_PER_PIXEL;
/// What a slot's sequence grows by when the host starts writing it: odd while it writes.
const SEQUENCE_WRITING: u64 = 1;
/// What a slot's sequence has grown by when the host has written it: even again.
const SEQUENCE_WRITTEN: u64 = 2;
const SIZE: usize = HEADER + SLOTS * CAPACITY;
/// A slot's pixels start on a page of their own: a slot's bytes are rounded up to this.
const PAGE: usize = 4096;

#[repr(C)]
struct Slot {
    width: AtomicU32,
    height: AtomicU32,
    /// 1 when the picture has anything to show (a pixel that is not fully transparent).
    visible: AtomicU32,
    /// What the picture is of, in its host's own numbers ([`Shared::set_state`]); 0 when it says
    /// nothing.
    state: AtomicU32,
    /// Odd while the host writes the slot; 0 before its first picture.
    sequence: AtomicU64,
}

#[repr(C)]
struct Header {
    magic: AtomicU32,
    /// The slot of the latest picture.
    latest: AtomicU32,
    slots: [Slot; SLOTS],
    /// The largest picture the memory holds, set by its maker; 0 (memory made before views
    /// existed, or by [`Shared::create`]): [`MAX_WIDTH`] x [`MAX_HEIGHT`]. The magic stays: the
    /// fields before these are where they were, and a side that does not know these reads only
    /// memory of the full size.
    limit_width: AtomicU32,
    limit_height: AtomicU32,
    /// The cursor's shape over the picture, in the host's own numbers; 0: the arrow.
    cursor: AtomicU32,
    /// How often the host asked the game to close what the picture shows.
    closes: AtomicU32,
    /// 1 while the host wants to hear of every frame presented. A host from before says 0.
    frames_wanted: AtomicU32,
    /// 1 while nobody can see the picture. A game from before says 0.
    unseen: AtomicU32,
    /// When each slot's picture was begun ([`clock`]); 0: not said.
    begun: [AtomicU64; SLOTS],
    /// What of each slot's picture differs from the one before it ([`Part::packed`]); 0: not said.
    changed: [AtomicU64; SLOTS],
}

const _: () = assert!(std::mem::size_of::<Header>() <= HEADER);
// The screen's memory is as large as it always was.
const _: () = assert!(bytes_for(MAX_WIDTH, MAX_HEIGHT) == SIZE);

pub struct Shared {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    /// The largest picture it holds.
    width: u32,
    height: u32,
    /// The bytes of one slot.
    capacity: usize,
    /// Mapped to read alone ([`Shared::open`]): nothing is written through it.
    read_only: bool,
    /// What the pictures written from now on are of ([`Shared::set_state`]).
    state: AtomicU32,
    /// When the next picture written was begun ([`Shared::set_begun`]).
    begun: AtomicU64,
}

/// The bytes of one slot of pictures up to `width` x `height`, whole pages.
const fn slot_bytes(width: u32, height: u32) -> usize {
    (width as usize * height as usize * BYTES_PER_PIXEL).next_multiple_of(PAGE)
}

/// The bytes of memory for pictures up to `width` x `height`: the header and three slots.
pub const fn bytes_for(width: u32, height: u32) -> usize {
    HEADER + SLOTS * slot_bytes(width, height)
}

/// How a section is mapped: to read alone, or to read and write.
fn access(read_only: bool) -> FILE_MAP {
    if read_only {
        FILE_MAP_READ
    } else {
        FILE_MAP_ALL_ACCESS
    }
}

/// `text` as Windows takes a name.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

// SAFETY: the mapping is plain memory, reached only through atomics and the sequence protocol.
unsafe impl Send for Shared {}

/// A picture read from the memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Grows with every picture.
    pub sequence: u64,
    pub visible: bool,
    /// What it is of, as its host said ([`Shared::set_state`]); 0 when it said nothing.
    pub state: u32,
    /// When its host began it ([`clock`]); 0 when it did not say.
    pub begun: u64,
    slot: usize,
}

impl Shared {
    /// Make the memory (the game does, before it starts the host). It has no name: the host
    /// is handed it when it starts ([`crate::launch`]), and nothing else can open it.
    pub fn create() -> std::io::Result<Self> {
        Self::make(MAX_WIDTH, MAX_HEIGHT, false, None)
    }

    /// Make memory for pictures up to `width` x `height` (a page drawn into the world, handed
    /// to a running host by duplicating its handle). Refused for no size or one over 4K.
    pub fn create_sized(width: u32, height: u32) -> std::io::Result<Self> {
        if width == 0 || width > MAX_WIDTH || height == 0 || height > MAX_HEIGHT {
            return Err(std::io::Error::other(format!(
                "a picture of {width} x {height} pixels cannot be shared (1 to {MAX_WIDTH} x 1 \
                 to {MAX_HEIGHT})"
            )));
        }
        Self::make(width, height, true, None)
    }

    /// Make memory for pictures up to `width` x `height` that others open by `name`, those
    /// `access` lets. A name that is taken is refused: its memory would be someone else's.
    pub fn create_named(
        width: u32,
        height: u32,
        name: &str,
        access: &SECURITY_ATTRIBUTES,
    ) -> std::io::Result<Self> {
        Self::make(width, height, true, Some((name, access)))
    }

    /// Make memory for pictures up to `width` x `height`; `sized`: the size goes in the header
    /// (else it stays 0, as the screen's memory always had it). `named`: its name, and who may
    /// open it by that.
    fn make(
        width: u32,
        height: u32,
        sized: bool,
        named: Option<(&str, &SECURITY_ATTRIBUTES)>,
    ) -> std::io::Result<Self> {
        let size = bytes_for(width, height) as u64;
        let name = named.map(|(name, _)| wide(name));
        // SAFETY: a pagefile-backed mapping of a fixed size; the name and the attributes live
        // through the call.
        let (handle, taken) = unsafe {
            let handle = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                named.map(|(_, access)| std::ptr::from_ref(access)),
                PAGE_READWRITE,
                (size >> 32) as u32,
                size as u32,
                name.as_ref()
                    .map_or(PCWSTR::null(), |name| PCWSTR(name.as_ptr())),
            );
            (handle, GetLastError() == ERROR_ALREADY_EXISTS)
        };
        let handle = handle.map_err(std::io::Error::other)?;
        if taken && named.is_some() {
            // SAFETY: the handle is ours and not used again.
            let _ = unsafe { CloseHandle(handle) };
            return Err(std::io::Error::other("the picture's name is taken"));
        }
        let shared = Self::map(handle, width, height, false)?;
        let header = shared.header();
        if sized {
            header.limit_width.store(width, Ordering::Release);
            header.limit_height.store(height, Ordering::Release);
        }
        header.magic.store(MAGIC, Ordering::Release);
        Ok(shared)
    }

    /// The memory's handle, to hand to the host.
    pub fn handle(&self) -> HANDLE {
        self.handle
    }

    /// The largest picture it holds.
    pub fn limit(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The memory the game handed this host, by its handle's number: all of it, as large as
    /// its header says.
    pub fn from_handle(handle: usize) -> std::io::Result<Self> {
        Self::from_section(HANDLE(handle as *mut std::ffi::c_void), false)
    }

    /// The memory called `name`, opened to read alone (the game does, for the overlay's).
    pub fn open(name: &str) -> std::io::Result<Self> {
        let name = wide(name);
        // SAFETY: a valid name; the handle is owned below.
        let handle = unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, PCWSTR(name.as_ptr())) }
            .map_err(std::io::Error::other)?;
        Self::from_section(handle, true)
    }

    /// The memory behind `handle`, all of it, as large as its header says.
    fn from_section(handle: HANDLE, read_only: bool) -> std::io::Result<Self> {
        // The header first, for the size; then the whole memory.
        let header = Self::map_bytes(handle, HEADER, read_only)?;
        // SAFETY: HEADER bytes are mapped; Header is atomics only.
        let (magic, width, height) = unsafe {
            let header = &*header.Value.cast::<Header>();
            (
                header.magic.load(Ordering::Acquire),
                header.limit_width.load(Ordering::Acquire),
                header.limit_height.load(Ordering::Acquire),
            )
        };
        // SAFETY: the view is ours and not used again.
        let _ = unsafe { UnmapViewOfFile(header) };
        let fail = |why: &str| {
            // SAFETY: the handle is ours and not used again.
            let _ = unsafe { CloseHandle(handle) };
            Err(std::io::Error::other(why.to_owned()))
        };
        if magic != MAGIC {
            return fail(
                "not a NUI picture of this version (the game and the page host do not match)",
            );
        }
        let (width, height) = match (width, height) {
            (0, 0) => (MAX_WIDTH, MAX_HEIGHT),
            (1..=MAX_WIDTH, 1..=MAX_HEIGHT) => (width, height),
            _ => return fail("the picture's memory says a size it cannot have"),
        };
        Self::map(handle, width, height, read_only)
    }

    /// Map `bytes` of the section `handle` names; the handle is closed when it cannot be.
    fn map_bytes(
        handle: HANDLE,
        bytes: usize,
        read_only: bool,
    ) -> std::io::Result<MEMORY_MAPPED_VIEW_ADDRESS> {
        // SAFETY: maps the first `bytes` of the section; a section smaller fails here.
        let view = unsafe { MapViewOfFile(handle, access(read_only), 0, 0, bytes) };
        if view.Value.is_null() {
            let error = std::io::Error::last_os_error();
            // SAFETY: the handle is ours and not used again.
            let _ = unsafe { CloseHandle(handle) };
            return Err(error);
        }
        Ok(view)
    }

    fn map(handle: HANDLE, width: u32, height: u32, read_only: bool) -> std::io::Result<Self> {
        let size = bytes_for(width, height);
        let view = Self::map_bytes(handle, size, read_only)?;
        // What the system mapped (whole pages), at least what the header says.
        let mut found = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: asks about our own view, into a struct of ours.
        let asked = unsafe {
            VirtualQuery(
                Some(view.Value.cast_const()),
                &mut found,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if asked == 0 || found.RegionSize < size {
            // SAFETY: the view and handle are ours and not used again.
            unsafe {
                let _ = UnmapViewOfFile(view);
                let _ = CloseHandle(handle);
            }
            return Err(std::io::Error::other(
                "the picture's memory is smaller than its header says",
            ));
        }
        Ok(Self {
            handle,
            view,
            width,
            height,
            capacity: slot_bytes(width, height),
            read_only,
            state: AtomicU32::new(0),
            begun: AtomicU64::new(0),
        })
    }

    /// The next picture written was begun at `begun`, a time of [`clock`]'s (the host).
    pub fn set_begun(&self, begun: u64) {
        self.begun.store(begun, Ordering::Release);
    }

    /// Whether the host wants to hear of every frame the game presents (the host).
    pub fn want_frames(&self, wanted: bool) {
        if !self.read_only {
            let header = self.header();
            header
                .frames_wanted
                .store(u32::from(wanted), Ordering::Release);
        }
    }

    /// Whether the host wants to hear of every frame presented (the game).
    pub fn frames_wanted(&self) -> bool {
        self.header().frames_wanted.load(Ordering::Acquire) == 1
    }

    /// Whether nobody can see the picture now, so that few are enough (the game).
    pub fn set_unseen(&self, unseen: bool) {
        if !self.read_only {
            let word = &self.header().unseen;
            word.store(u32::from(unseen), Ordering::Release);
        }
    }

    /// Whether nobody can see the picture now (the host).
    pub fn unseen(&self) -> bool {
        self.header().unseen.load(Ordering::Acquire) == 1
    }

    /// The pictures written from now on are of `state` (the host; the numbers are its own).
    pub fn set_state(&self, state: u32) {
        self.state.store(state, Ordering::Release);
    }

    /// The cursor over the picture has `shape` now (the host; the numbers are its own).
    pub fn set_cursor(&self, shape: u32) {
        if !self.read_only {
            self.header().cursor.store(shape, Ordering::Release);
        }
    }

    /// The cursor's shape over the picture, as its host last said.
    pub fn cursor(&self) -> u32 {
        self.header().cursor.load(Ordering::Acquire)
    }

    /// Ask the game to close what the picture shows (the host).
    pub fn ask_close(&self) {
        if !self.read_only {
            self.header().closes.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// How often the host asked the game to close what the picture shows: a number that moved
    /// is a new asking.
    pub fn closes(&self) -> u32 {
        self.header().closes.load(Ordering::Acquire)
    }

    fn header(&self) -> &Header {
        // SAFETY: the view is at least HEADER bytes, page-aligned, zero-initialised by the
        // system, and Header is atomics only.
        unsafe { &*self.view.Value.cast::<Header>() }
    }

    fn pixels(&self, slot: usize) -> *mut u8 {
        // SAFETY: every slot's `capacity` bytes are inside the view.
        unsafe {
            self.view
                .Value
                .cast::<u8>()
                .add(HEADER + slot.min(SLOTS - 1) * self.capacity)
        }
    }

    /// Whether a picture of `width` x `height` fits.
    fn fits(&self, width: u32, height: u32) -> bool {
        width > 0 && width <= self.width && height > 0 && height <= self.height
    }

    /// Publish a picture (the host). `bgra` is `width * height * 4` bytes.
    pub fn write(&self, width: u32, height: u32, visible: bool, bgra: &[u8]) -> bool {
        if bgra.len() != width as usize * height as usize * BYTES_PER_PIXEL {
            return false;
        }
        self.write_with(width, height, |pixels| {
            pixels.copy_from_slice(bgra);
            Some(visible)
        })
    }

    /// Publish a picture (the host) that `fill` puts straight into the memory: `width *
    /// height * 4` bytes, rows top to bottom. `fill` says whether anything shows, or `None`
    /// when it could not fill them: then the picture before stays the latest, and `false` comes
    /// back.
    pub fn write_with(
        &self,
        width: u32,
        height: u32,
        fill: impl FnOnce(&mut [u8]) -> Option<bool>,
    ) -> bool {
        self.write_slot(width, height, |latest, _, pixels| {
            let visible = fill(pixels)?;
            Some((visible, self.changed(latest, (width, height), pixels)))
        })
    }

    /// Publish a picture (the host) of the rows `row` gives, from the top one, `width * 4` bytes
    /// each. Each is looked at once, and only those are copied that the memory does not hold yet.
    pub fn write_rows<'a>(&self, width: u32, height: u32, row: impl Fn(usize) -> &'a [u8]) -> bool {
        self.write_slot(width, height, |latest, held, pixels| {
            let size = (width, height);
            let before = self.same_size(latest, size);
            let stale = before.and_then(|_| self.stale(held, latest, size));
            let (mut changed, mut some) = (Part::NONE, false);
            let length = width as usize * BYTES_PER_PIXEL;
            for (y, to) in pixels.chunks_exact_mut(length).enumerate() {
                let from = row(y);
                let old = before.map(|before| &before[y * length..][..length]);
                let part = match old {
                    Some(old) if old == from => None,
                    Some(old) => Some(Part::of_row(old, from, y as u32)),
                    None => Some(Part::whole(width, y as u32 + 1)),
                };
                if part.is_some() || stale.is_none_or(|stale| stale.has_row(y as u32)) {
                    to.copy_from_slice(from);
                }
                if let Some(part) = part {
                    changed = changed.with(part);
                    some = some || shows(from);
                }
            }
            // What did not change is only looked through when nothing that did shows.
            Some((some || shows(pixels), changed))
        })
    }

    /// Write the next picture into the slot for it: `fill` is given the latest picture's slot and
    /// number, this one's slot with the number of what it still holds, and its pixels; it says
    /// whether anything shows and what differs from the latest.
    fn write_slot(
        &self,
        width: u32,
        height: u32,
        fill: impl FnOnce((usize, u64), (usize, u64), &mut [u8]) -> Option<(bool, Part)>,
    ) -> bool {
        let length = width as usize * height as usize * BYTES_PER_PIXEL;
        if self.read_only || !self.fits(width, height) {
            return false;
        }
        let header = self.header();
        let latest = header.latest.load(Ordering::Acquire) as usize % SLOTS;
        // The host alone writes: the latest picture's number is the highest.
        let last = header.slots[latest].sequence.load(Ordering::Acquire);
        let index = (latest + 1) % SLOTS;
        let slot = &header.slots[index];
        let held = slot
            .sequence
            .swap(last + SEQUENCE_WRITING, Ordering::AcqRel);
        // SAFETY: length <= capacity by the bounds above, inside the slot; only the host
        // writes it, and the reader copes with torn reads through the sequence.
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.pixels(index), length) };
        let begun = self.begun.swap(0, Ordering::AcqRel);
        let Some((visible, changed)) = fill((latest, last), (index, held), pixels) else {
            // Written over in part, and never named: no picture at all.
            slot.sequence.store(0, Ordering::Release);
            return false;
        };
        slot.width.store(width, Ordering::Release);
        slot.height.store(height, Ordering::Release);
        slot.visible.store(u32::from(visible), Ordering::Release);
        slot.state
            .store(self.state.load(Ordering::Acquire), Ordering::Release);
        header.begun[index].store(begun, Ordering::Release);
        header.changed[index].store(changed.packed(), Ordering::Release);
        slot.sequence
            .store(last + SEQUENCE_WRITTEN, Ordering::Release);
        header.latest.store(index as u32, Ordering::Release);
        true
    }

    /// The pixels of the picture in `slot` numbered `sequence` (0: none), when it has this `size`.
    fn same_size(&self, (slot, sequence): (usize, u64), size: (u32, u32)) -> Option<&[u8]> {
        let header = &self.header().slots[slot];
        let its = (
            header.width.load(Ordering::Acquire),
            header.height.load(Ordering::Acquire),
        );
        let length = size.0 as usize * size.1 as usize * BYTES_PER_PIXEL;
        // SAFETY: a slot of that size, so inside the view; the host alone writes, and writes
        // another slot now.
        (sequence != 0 && its == size)
            .then(|| unsafe { std::slice::from_raw_parts(self.pixels(slot), length) })
    }

    /// What of the picture `held`, a slot's old one, differs from the `latest`. None when that is
    /// not known: then all of it may.
    fn stale(&self, held: (usize, u64), latest: (usize, u64), size: (u32, u32)) -> Option<Part> {
        let pictures = SLOTS - 1;
        let expected = latest
            .1
            .checked_sub(pictures as u64 * SEQUENCE_WRITTEN)
            .filter(|expected| *expected == held.1)?;
        self.same_size((held.0, expected), size)?;
        (0..pictures).try_fold(Part::NONE, |part, back| {
            let between = (latest.0 + SLOTS - back) % SLOTS;
            self.same_size((between, latest.1), size)?;
            let packed = self.header().changed[between].load(Ordering::Acquire);
            Some(part.with(Part::unpacked(packed, size.0, size.1)?))
        })
    }

    /// What of `pixels`, a picture of `size`, differs from the `latest` one: all of it when there is
    /// none, or one of another size.
    fn changed(&self, latest: (usize, u64), size: (u32, u32), pixels: &[u8]) -> Part {
        match self.same_size(latest, size) {
            Some(before) => Part::between(before, pixels, size.0),
            None => Part::whole(size.0, size.1),
        }
    }

    /// The part of `latest` (as [`Self::peek`] gave it) that a reader copies who holds the picture
    /// numbered `held`, of the same size, from this memory. None when that is not known any more:
    /// then all of it.
    pub fn changed_since(&self, held: u64, latest: Picture) -> Option<Part> {
        let behind = latest.sequence.checked_sub(held)? / SEQUENCE_WRITTEN;
        if behind >= SLOTS as u64 {
            return None;
        }
        let header = self.header();
        let mut part = Part::NONE;
        for back in 0..behind {
            let index = (latest.slot + SLOTS - back as usize) % SLOTS;
            let (slot, sequence) = (
                &header.slots[index],
                latest.sequence - back * SEQUENCE_WRITTEN,
            );
            let same = || slot.sequence.load(Ordering::Acquire) == sequence;
            let size = (
                slot.width.load(Ordering::Acquire),
                slot.height.load(Ordering::Acquire),
            );
            let packed = header.changed[index].load(Ordering::Acquire);
            if !same() || size != (latest.width, latest.height) {
                return None;
            }
            part = part.with(Part::unpacked(packed, latest.width, latest.height)?);
        }
        Some(part)
    }

    /// The latest picture's state, without its pixels. `None` before the first.
    pub fn peek(&self) -> Option<Picture> {
        let header = self.header();
        let index = header.latest.load(Ordering::Acquire) as usize % SLOTS;
        let slot = &header.slots[index];
        let sequence = slot.sequence.load(Ordering::Acquire);
        if sequence == 0 || sequence & SEQUENCE_WRITING == SEQUENCE_WRITING {
            return None;
        }
        let picture = Picture {
            width: slot.width.load(Ordering::Acquire),
            height: slot.height.load(Ordering::Acquire),
            sequence,
            visible: slot.visible.load(Ordering::Acquire) != 0,
            state: slot.state.load(Ordering::Acquire),
            begun: header.begun[index].load(Ordering::Acquire),
            slot: index,
        };
        let sane = self.fits(picture.width, picture.height);
        (sane && slot.sequence.load(Ordering::Acquire) == sequence).then_some(picture)
    }

    /// Whether `picture` is still whole in its slot.
    fn holds(&self, picture: Picture) -> bool {
        self.header().slots[picture.slot % SLOTS]
            .sequence
            .load(Ordering::Acquire)
            == picture.sequence
    }

    /// Copy the latest picture into `output` (the game). `None` when there is none, it does
    /// not fit, or the host wrote over it while this read: ask again next frame.
    pub fn read(&self, output: &mut [u8]) -> Option<Picture> {
        let picture = self.peek()?;
        let length = picture.width as usize * picture.height as usize * BYTES_PER_PIXEL;
        if output.len() < length {
            return None;
        }
        // SAFETY: length <= capacity, inside the slot; a torn copy is discarded by the check
        // below.
        unsafe {
            std::ptr::copy_nonoverlapping(self.pixels(picture.slot), output.as_mut_ptr(), length)
        };
        self.holds(picture).then_some(picture)
    }

    /// Copy the picture `expected` (as [`Self::peek`] gave it) into `output`, a row every
    /// `pitch` bytes (the game's upload memory, laid out as its graphics card wants): one copy,
    /// no other. `None` when it does not fit, or the host wrote over it (before or while this
    /// read): ask again next frame.
    pub fn read_rows(&self, expected: Picture, output: &mut [u8], pitch: usize) -> Option<()> {
        let whole = Part::whole(expected.width, expected.height);
        self.read_part(expected, whole, output, pitch)
    }

    /// As [`Self::read_rows`], `part` of it alone: each of its pixels goes where it would with all
    /// of them, and nothing else of `output` is touched.
    pub fn read_part(
        &self,
        expected: Picture,
        part: Part,
        output: &mut [u8],
        pitch: usize,
    ) -> Option<()> {
        let row = expected.width as usize * BYTES_PER_PIXEL;
        let height = expected.height as usize;
        if pitch < row || output.len() < pitch * height.saturating_sub(1) + row {
            return None;
        }
        if part.right > expected.width || part.bottom > expected.height || !self.holds(expected) {
            return None;
        }
        let pixels = self.pixels(expected.slot);
        let from = part.left as usize * BYTES_PER_PIXEL;
        let bytes = part.right.saturating_sub(part.left) as usize * BYTES_PER_PIXEL;
        let lines = output.chunks_mut(pitch).enumerate();
        let rows = part.bottom.saturating_sub(part.top) as usize;
        for (y, line) in lines.skip(part.top as usize).take(rows) {
            // SAFETY: row * height <= capacity (the picture's bounds were checked by `peek`), and
            // the part lies within the picture, so inside the slot and the line; a torn copy is
            // discarded by the check below.
            unsafe {
                let source = pixels.add(y * row + from);
                std::ptr::copy_nonoverlapping(source, line.as_mut_ptr().add(from), bytes);
            }
        }
        self.holds(expected).then_some(())
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: the view and handle are ours and not used again.
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}

mod clock;
#[cfg(test)]
mod layout_pins;
mod part;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_written_by_one_side_is_read_whole_by_the_other() {
        use windows::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle};
        use windows::Win32::System::Threading::GetCurrentProcess;
        let game = Shared::create().unwrap();
        // The host's handle, as the game hands it over.
        let mut handed = HANDLE::default();
        // SAFETY: duplicates a handle of this process into this process.
        unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                game.handle(),
                GetCurrentProcess(),
                &mut handed,
                0,
                false,
                DUPLICATE_SAME_ACCESS,
            )
        }
        .unwrap();
        let host = Shared::from_handle(handed.0 as usize).unwrap();
        let mut buffer = vec![0u8; 4 * 4 * 4];
        assert!(game.peek().is_none() && game.read(&mut buffer).is_none());
        let pixels: Vec<u8> = (0..2 * 3 * 4).collect();
        assert!(host.write(2, 3, true, &pixels));
        let picture = game.read(&mut buffer).unwrap();
        assert_eq!(
            (picture.width, picture.height, picture.visible),
            (2, 3, true)
        );
        assert_eq!(&buffer[..pixels.len()], pixels.as_slice());
        // Row by row into memory laid out with a wider pitch, as a graphics card wants it.
        let mut rows = vec![0xffu8; 16 * 3];
        game.read_rows(picture, &mut rows, 16).unwrap();
        for y in 0..3 {
            assert_eq!(&rows[y * 16..y * 16 + 8], &pixels[y * 8..y * 8 + 8]);
            assert!(rows[y * 16 + 8..y * 16 + 16].iter().all(|b| *b == 0xff));
        }
        // Too small, or a picture that is no longer the one peeked.
        assert!(
            game.read_rows(picture, &mut rows[..16 * 2 + 7], 16)
                .is_none()
        );
        assert!(game.read_rows(picture, &mut rows, 7).is_none());
        // Unchanged until the host writes again.
        assert_eq!(game.peek().unwrap().sequence, picture.sequence);
        assert!(host.write(1, 1, false, &[0; 4]));
        let next = game.peek().unwrap();
        assert!(next.sequence > picture.sequence && !next.visible);
        // The picture before is still whole (the host writes elsewhere) until two more come.
        game.read_rows(picture, &mut rows, 16).unwrap();
        assert_eq!(&rows[16..24], &pixels[8..16]);
        assert!(host.write(1, 1, false, &[0; 4]));
        game.read_rows(picture, &mut rows, 16).unwrap();
        assert!(host.write(1, 1, false, &[0; 4]));
        assert!(game.read_rows(picture, &mut rows, 16).is_none());
        // The next one, written after it, not yet.
        assert!(game.read_rows(next, &mut rows, 16).is_some());
        // Filled in place; one that could not be leaves the picture before.
        assert!(host.write_with(2, 1, |pixels| {
            pixels.copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
            Some(true)
        }));
        let filled = game.read(&mut buffer).unwrap();
        assert!(filled.visible && buffer[..8] == [1, 2, 3, 4, 5, 6, 7, 8]);
        assert!(!host.write_with(2, 1, |pixels| {
            pixels[0] = 9;
            None
        }));
        assert_eq!(game.read(&mut buffer), Some(filled));
        assert!(host.write(1, 1, true, &[7; 4]));
        assert!(game.read(&mut buffer).unwrap().sequence > filled.sequence);
        assert!(!host.write_with(0, 1, |_| Some(true)));
        // Refused: the wrong length, no size, too large, a buffer too small.
        assert!(!host.write(2, 2, true, &[0; 4]));
        assert!(!host.write(0, 1, true, &[]));
        assert!(!host.write(MAX_WIDTH + 1, 1, true, &[]));
        assert!(host.write(4, 4, true, &[9; 64]));
        assert!(game.read(&mut buffer[..8]).is_none());
        assert!(Shared::from_handle(0).is_err());
    }

    /// The host's copy of `game`'s handle, as the game hands it over.
    fn handed(game: &Shared) -> usize {
        use windows::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle};
        use windows::Win32::System::Threading::GetCurrentProcess;
        let mut handed = HANDLE::default();
        // SAFETY: duplicates a handle of this process into this process.
        unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                game.handle(),
                GetCurrentProcess(),
                &mut handed,
                0,
                false,
                DUPLICATE_SAME_ACCESS,
            )
        }
        .unwrap();
        handed.0 as usize
    }

    #[test]
    fn memory_for_one_size_holds_pictures_up_to_it_and_says_its_size() {
        let game = Shared::create_sized(64, 32).unwrap();
        assert_eq!(game.limit(), (64, 32));
        // Three slots of whole pages after the header: far less than the screen's 4K.
        assert_eq!(bytes_for(64, 32), HEADER + 3 * 8192);
        let host = Shared::from_handle(handed(&game)).unwrap();
        assert_eq!(host.limit(), (64, 32));
        let pixels = vec![7u8; 64 * 32 * 4];
        assert!(host.write(64, 32, true, &pixels));
        let mut buffer = vec![0u8; pixels.len()];
        let picture = game.read(&mut buffer).unwrap();
        assert_eq!((picture.width, picture.height), (64, 32));
        assert_eq!(buffer, pixels);
        // Smaller is fine; larger in either way is refused.
        assert!(host.write(10, 10, false, &[0; 400]));
        assert!(!host.write(65, 1, true, &[0; 260]));
        assert!(!host.write(1, 33, true, &[0; 132]));
        // The screen's memory still holds 4K, and its header says no size (as before views).
        let screen = Shared::create().unwrap();
        assert_eq!(screen.limit(), (MAX_WIDTH, MAX_HEIGHT));
        assert_eq!(screen.header().limit_width.load(Ordering::Acquire), 0);
        let host = Shared::from_handle(handed(&screen)).unwrap();
        assert_eq!(host.limit(), (MAX_WIDTH, MAX_HEIGHT));
        // No size, or one over 4K, is no memory.
        assert!(Shared::create_sized(0, 10).is_err());
        assert!(Shared::create_sized(MAX_WIDTH + 1, 10).is_err());
        assert!(Shared::create_sized(10, MAX_HEIGHT + 1).is_err());
    }

    #[test]
    fn the_overlay_s_picture_is_opened_by_name_to_read_alone() {
        let name = format!("Local\\romevi-test-{}", std::process::id());
        let access = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        let host = Shared::create_named(8, 4, &name, &access).unwrap();
        assert!(
            Shared::create_named(8, 4, &name, &access).is_err(),
            "a name that is taken is someone else's memory"
        );
        let game = Shared::open(&name).unwrap();
        assert_eq!(game.limit(), (8, 4));
        host.set_state(2);
        assert!(host.write(1, 1, true, &[1, 2, 3, 4]));
        let mut buffer = [0u8; 4];
        let picture = game.read(&mut buffer).unwrap();
        assert_eq!((picture.state, buffer), (2, [1, 2, 3, 4]));
        // The game writes nothing into it, not even by mistake.
        assert!(!game.write(1, 1, true, &[9; 4]));
        game.ask_close();
        game.set_cursor(3);
        assert_eq!((host.closes(), host.cursor()), (0, 0));
        // What the host asks of the game.
        host.ask_close();
        host.set_cursor(1);
        assert_eq!((game.closes(), game.cursor()), (1, 1));
        assert_eq!(game.peek().unwrap().sequence, picture.sequence);
        drop((host, game));
        assert!(Shared::open(&name).is_err(), "gone with the last handle");
    }

    #[test]
    fn a_reader_copies_only_what_changed_since_the_picture_it_holds() {
        const WIDTH: u32 = 8;
        const HEIGHT: u32 = 6;
        let memory = Shared::create_sized(WIDTH, HEIGHT).unwrap();
        let mut page = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
        let mut write = |changes: &[(u32, u32)]| {
            for (x, y) in changes {
                page[((y * WIDTH + x) * 4) as usize] += 1;
            }
            assert!(memory.write(WIDTH, HEIGHT, true, &page));
            (memory.peek().unwrap(), page.clone())
        };
        let part = |left, top, right, bottom| Part {
            left,
            top,
            right,
            bottom,
        };
        let (first, pixels) = write(&[]);
        // The first is all new, to one who holds none.
        assert_eq!(
            memory.changed_since(0, first),
            Some(Part::whole(WIDTH, HEIGHT))
        );
        let mut held = pixels;
        let (second, _) = write(&[(2, 1), (4, 3)]);
        assert_eq!(
            memory.changed_since(first.sequence, second),
            Some(part(2, 1, 5, 4))
        );
        // One it did not see between: both changes.
        let (third, wanted) = write(&[(7, 5)]);
        assert_eq!(
            memory.changed_since(second.sequence, third),
            Some(part(7, 5, 8, 6))
        );
        let both = memory.changed_since(first.sequence, third).unwrap();
        assert_eq!(both, part(2, 1, 8, 6));
        memory
            .read_part(third, both, &mut held, WIDTH as usize * 4)
            .unwrap();
        assert_eq!(held, wanted);
        // Nothing changed; too long ago; another size; not of this picture.
        let (fourth, _) = write(&[]);
        assert!(
            memory
                .changed_since(third.sequence, fourth)
                .unwrap()
                .is_empty()
        );
        assert_eq!(memory.changed_since(first.sequence, fourth), None);
        assert_eq!(memory.changed_since(fourth.sequence + 2, fourth), None);
        assert!(memory.write(2, 2, true, &[0; 16]));
        let small = memory.peek().unwrap();
        assert_eq!(
            memory.changed_since(fourth.sequence, small),
            Some(Part::whole(2, 2))
        );
        assert_eq!(memory.changed_since(third.sequence, small), None);
        let outside = part(0, 0, 3, 2);
        assert!(memory.read_part(small, outside, &mut held, 8).is_none());
    }

    #[test]
    fn a_picture_says_when_it_was_begun_and_the_host_whether_it_wants_frames() {
        let memory = Shared::create_sized(1, 1).unwrap();
        let before = clock();
        memory.set_begun(clock());
        assert!(memory.write(1, 1, true, &[1; 4]));
        let begun = memory.peek().unwrap().begun;
        assert!(begun >= before && begun <= clock());
        assert!(memory.write(1, 1, true, &[2; 4]));
        assert_eq!(memory.peek().unwrap().begun, 0, "not said of this one");
        assert!(!memory.frames_wanted());
        memory.want_frames(true);
        assert!(memory.frames_wanted());
        memory.want_frames(false);
        assert!(!memory.frames_wanted());
        assert!(!memory.unseen(), "seen until the game says otherwise");
        memory.set_unseen(true);
        assert!(memory.unseen() && !memory.frames_wanted());
        memory.set_unseen(false);
        assert!(!memory.unseen());
    }

    #[test]
    fn a_picture_written_row_by_row_is_whole_though_only_what_differs_is_copied() {
        const WIDTH: u32 = 6;
        const HEIGHT: u32 = 5;
        const ROW: usize = WIDTH as usize * 4;
        let rows = Shared::create_sized(WIDTH, HEIGHT).unwrap();
        let plain = Shared::create_sized(WIDTH, HEIGHT).unwrap();
        let mut page = vec![0u8; ROW * HEIGHT as usize];
        let mut read = vec![0u8; page.len()];
        // A pixel here and there, the same page again and again, and one that goes clear.
        let steps = [0usize, 7, 7, 29, 12, 12, 12, 12, 3, 3, 25, 0, 18];
        for (step, at) in steps.into_iter().enumerate() {
            page[at * 4 + 3] = (step % 4) as u8;
            assert!(rows.write_rows(WIDTH, HEIGHT, |y| &page[y * ROW..][..ROW]));
            assert!(plain.write(WIDTH, HEIGHT, shows(&page), &page));
            let picture = rows.read(&mut read).unwrap();
            assert_eq!(read, page, "step {step}");
            assert_eq!(Some(picture), plain.peek(), "step {step}");
            let held = picture.sequence - SEQUENCE_WRITTEN;
            assert_eq!(
                rows.changed_since(held, picture),
                plain.changed_since(held, picture),
                "step {step}"
            );
        }
        // Another size between, and back: nothing old is left in it.
        assert!(rows.write_rows(2, 2, |_| &[9; 8]));
        page.fill(5);
        for _ in 0..4 {
            assert!(rows.write_rows(WIDTH, HEIGHT, |y| &page[y * ROW..][..ROW]));
            rows.read(&mut read).unwrap();
            assert_eq!(read, page);
        }
    }
}
