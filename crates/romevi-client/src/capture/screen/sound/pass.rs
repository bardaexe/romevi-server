// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The title's sound, taken where the title hands it to Windows. It plays a bed of static spatial
//! objects (`ISpatialAudioObjectRenderStream`): each pass begins (`BeginUpdatingAudioObjects`), asks
//! each object for its buffer (`GetBuffer`), fills them and ends (`EndUpdatingAudioObjects`). While a
//! recording runs, the functions here stand in those three places ([`super::slots`]): each calls the
//! one that stood there, and at a pass's end, before it, the buffers are mixed down ([`super::downmix`])
//! into the stream's [`Ring`]. Our voices never come by here: they play through a stream of their own.
//!
//! They run on the title's own audio thread, so they allocate, wait and log nothing, and any doubt
//! leaves the pass out. The title's call goes on in every case, with its own arguments.
//!
//! Two things they are ready for. A thread may be inside one of them, or between a pass's beginning
//! and its end, when a place is changed or put back: a pass counts only if its beginning was seen on
//! the same thread, and the functions and what they call stay for good. And something else may hook
//! the same place over ours and go on calling ours after we put back what was there; if ours then
//! goes in over it, the calls would go round. So one that comes back into ours on its way goes
//! straight to the first function that ever stood there ([`Method::first`]).

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use windows::Win32::Media::Audio::{AudioObjectType, ISpatialAudioObjectBase};
use windows::core::{HRESULT, Interface};

use romevi_nui::shm::clock;
use romevi_nui::sound::{Reader, Ring};

use super::downmix;
use crate::pages::capture::sight;

/// The classes whose places may be changed in one run of the game: Windows' own, and what another
/// output or spatial sound switched on may bring.
pub(super) const CLASSES: usize = 4;
/// The title's streams taken at once.
pub(super) const STREAMS: usize = 4;
/// The objects of one pass: a bed has 17.
const OBJECTS: usize = 32;
/// The most frames of one pass: 100 ms, ten times the usual.
const PASS_FRAMES: u32 = 4800;
/// A stream that had no pass this long gives its ring to another one: microseconds.
const QUIET: u64 = 1_000_000;

type Object = *mut c_void;
pub(super) type Begin = unsafe extern "system" fn(Object, *mut u32, *mut u32) -> HRESULT;
pub(super) type End = unsafe extern "system" fn(Object) -> HRESULT;
pub(super) type GetBuffer = unsafe extern "system" fn(Object, *mut *mut u8, *mut u32) -> HRESULT;

/// What our function in one place calls: for each class a function's address, 0 until it is changed.
pub(super) struct Method {
    /// What stood there when ours went in last.
    pub next: [AtomicUsize; CLASSES],
    /// What stood there when ours went in first.
    pub first: [AtomicUsize; CLASSES],
    /// This method's bit in [`INSIDE`].
    bit: u8,
}

impl Method {
    const fn new(bit: u8) -> Self {
        Self {
            next: [const { AtomicUsize::new(0) }; CLASSES],
            first: [const { AtomicUsize::new(0) }; CLASSES],
            bit,
        }
    }

    /// Call what stood in this place of class `class`; a call that came back into ours goes to the
    /// first that ever did.
    fn pass_on(&self, class: usize, call: impl FnOnce(usize) -> HRESULT) -> HRESULT {
        let inside = INSIDE.get();
        let target = if inside & self.bit == 0 {
            &self.next[class]
        } else {
            &self.first[class]
        };
        INSIDE.set(inside | self.bit);
        let result = call(target.load(Ordering::Acquire));
        INSIDE.set(inside);
        result
    }
}

pub(super) static BEGIN: Method = Method::new(1);
pub(super) static END: Method = Method::new(2);
pub(super) static GET_BUFFER: Method = Method::new(4);

/// Our functions, one of each a class.
pub(super) const BEGINS: [Begin; CLASSES] = [begin::<0>, begin::<1>, begin::<2>, begin::<3>];
pub(super) const ENDS: [End; CLASSES] = [end::<0>, end::<1>, end::<2>, end::<3>];
pub(super) const GET_BUFFERS: [GetBuffer; CLASSES] = [
    get_buffer::<0>,
    get_buffer::<1>,
    get_buffer::<2>,
    get_buffer::<3>,
];

/// A buffer the title was given for one object: where, and how much of it goes left and right.
#[derive(Clone, Copy)]
struct Buffer {
    object: Object,
    samples: *const f32,
    sides: [f32; 2],
}

/// A pass under way on this thread.
struct Pass {
    /// Its stream; null when none is under way.
    stream: Object,
    frames: usize,
    buffers: [Buffer; OBJECTS],
    count: usize,
    /// Something was not as expected: the pass is left out.
    odd: bool,
}

thread_local! {
    /// The methods whose functions this thread is inside of, by their bits.
    static INSIDE: Cell<u8> = const { Cell::new(0) };
    static PASS: RefCell<Pass> = const {
        RefCell::new(Pass {
            stream: std::ptr::null_mut(),
            frames: 0,
            buffers: [Buffer {
                object: std::ptr::null_mut(),
                samples: std::ptr::null(),
                sides: [0.0; 2],
            }; OBJECTS],
            count: 0,
            odd: false,
        })
    };
}

/// One stream's sound. The rings are made once and stay: a pass may still be written when the
/// recording is over.
struct Lane {
    /// The stream's address, 0 for none, and when its last pass was.
    stream: AtomicUsize,
    last: AtomicU64,
    ring: Box<Ring>,
    /// Used by the recording's thread alone.
    reader: Mutex<Reader>,
}

impl Lane {
    fn new() -> Self {
        let ring = Ring::new();
        Self {
            stream: AtomicUsize::new(0),
            last: AtomicU64::new(0),
            reader: Mutex::new(Reader::new(&ring)),
            ring,
        }
    }
}

static LANES: OnceLock<[Lane; STREAMS]> = OnceLock::new();
/// Whether a recording takes the passes now.
static TAKING: AtomicBool = AtomicBool::new(false);
/// The passes since [`take`], those left out, and the last one's frames and objects.
static PASSES: AtomicU64 = AtomicU64::new(0);
static ODD: AtomicU64 = AtomicU64::new(0);
static LAST_FRAMES: AtomicU32 = AtomicU32::new(0);
static LAST_OBJECTS: AtomicU32 = AtomicU32::new(0);

/// The passes are taken from now on, or not any more.
pub(super) fn take(taking: bool) {
    if taking {
        LANES.get_or_init(|| std::array::from_fn(|_| Lane::new()));
        // What an earlier recording left.
        drain(|_, _, _| ());
        PASSES.store(0, Ordering::Relaxed);
        ODD.store(0, Ordering::Relaxed);
    }
    TAKING.store(taking, Ordering::Release);
}

/// What was taken since the last time, to `take`: the stream (below [`STREAMS`]), when, and left and
/// right in turn. Only the recording's thread asks.
pub(super) fn drain(mut take: impl FnMut(usize, u64, &[f32])) {
    for (number, lane) in LANES.get().into_iter().flatten().enumerate() {
        let mut reader = lane.reader.lock().unwrap_or_else(PoisonError::into_inner);
        reader.drain(&lane.ring, |at, stereo| take(number, at, stereo));
    }
}

/// How the taking went, for the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Taken {
    pub passes: u64,
    /// Those left out: something was not as expected, or the ring had no room.
    pub left_out: u64,
    pub streams: usize,
    /// Of the last pass.
    pub frames: u32,
    pub objects: u32,
}

pub(super) fn taken() -> Taken {
    let lanes = || LANES.get().into_iter().flatten();
    let dropped: u64 = lanes().map(|lane| lane.ring.dropped()).sum();
    Taken {
        passes: passes(),
        left_out: ODD.load(Ordering::Relaxed) + dropped,
        streams: lanes()
            .filter(|lane| lane.stream.load(Ordering::Relaxed) != 0)
            .count(),
        frames: LAST_FRAMES.load(Ordering::Relaxed),
        objects: LAST_OBJECTS.load(Ordering::Relaxed),
    }
}

/// The passes seen since [`take`].
pub(super) fn passes() -> u64 {
    PASSES.load(Ordering::Relaxed)
}

/// The ring of `stream` at `now`: its own, or one nobody used for a while. None when all are taken.
fn lane(stream: Object, now: u64) -> Option<&'static Lane> {
    let lanes = LANES.get()?;
    let address = stream as usize;
    let own = |lane: &&Lane| lane.stream.load(Ordering::Acquire) == address;
    let taken_over = |lane: &&Lane| {
        let holder = lane.stream.load(Ordering::Acquire);
        let quiet = now.saturating_sub(lane.last.load(Ordering::Relaxed));
        let free = holder == 0 || quiet >= QUIET;
        free && lane
            .stream
            .compare_exchange(holder, address, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
    };
    let lane = lanes
        .iter()
        .find(own)
        .or_else(|| lanes.iter().find(taken_over))?;
    lane.last.store(now, Ordering::Relaxed);
    Some(lane)
}

/// `BeginUpdatingAudioObjects`: a pass begins, of the frames Windows says.
///
/// # Safety
/// Called in the place of the class's own method, with its arguments.
unsafe extern "system" fn begin<const CLASS: usize>(
    stream: Object,
    objects: *mut u32,
    frames: *mut u32,
) -> HRESULT {
    let result = BEGIN.pass_on(CLASS, |target| {
        // SAFETY: the address of the method that stood in this place, with the caller's arguments.
        unsafe { std::mem::transmute::<usize, Begin>(target)(stream, objects, frames) }
    });
    let _ = PASS.try_with(|pass| {
        let Ok(mut pass) = pass.try_borrow_mut() else {
            return;
        };
        pass.stream = std::ptr::null_mut();
        if result.is_err() || frames.is_null() || !TAKING.load(Ordering::Acquire) {
            return;
        }
        // SAFETY: the method succeeded, so it wrote the count where the caller said.
        let frames = unsafe { *frames };
        pass.stream = stream;
        pass.frames = frames as usize;
        pass.count = 0;
        pass.odd = !(1..=PASS_FRAMES).contains(&frames);
    });
    result
}

/// `GetBuffer`: the title is given the place for one object's samples.
///
/// # Safety
/// As [`begin`].
unsafe extern "system" fn get_buffer<const CLASS: usize>(
    object: Object,
    data: *mut *mut u8,
    length: *mut u32,
) -> HRESULT {
    let result = GET_BUFFER.pass_on(CLASS, |target| {
        // SAFETY: as in `begin`.
        unsafe { std::mem::transmute::<usize, GetBuffer>(target)(object, data, length) }
    });
    if result.is_err() || data.is_null() || length.is_null() {
        return result;
    }
    let _ = PASS.try_with(|pass| {
        let Ok(mut pass) = pass.try_borrow_mut() else {
            return;
        };
        if pass.stream.is_null() || pass.odd {
            return;
        }
        // SAFETY: the method succeeded, so it wrote both where the caller said.
        let (samples, bytes) = unsafe { (*data, *length as usize) };
        let samples = samples.cast::<f32>();
        if samples.is_null() || !samples.is_aligned() || bytes < pass.frames * size_of::<f32>() {
            pass.odd = true;
            return;
        }
        let Some(sides) = downmix::sides(kind(object)) else {
            return;
        };
        let buffer = Buffer {
            object,
            samples,
            sides,
        };
        let count = pass.count;
        let mut known = pass.buffers[..count].iter_mut();
        if let Some(same) = known.find(|known| known.object == object) {
            *same = buffer;
        } else if count < OBJECTS {
            pass.buffers[count] = buffer;
            pass.count += 1;
        } else {
            pass.odd = true;
        }
    });
    result
}

/// Which speaker `object` is: asked while the title calls it, so it is alive.
fn kind(object: Object) -> AudioObjectType {
    // SAFETY: the object the title's call is on, borrowed for this call; then a plain question of it.
    unsafe {
        ISpatialAudioObjectBase::from_raw_borrowed(&object)
            .and_then(|object| object.GetAudioObjectType().ok())
            .unwrap_or_default()
    }
}

/// `EndUpdatingAudioObjects`: the title filled its buffers, which are its own until the method is
/// called: they are read first.
///
/// # Safety
/// As [`begin`].
unsafe extern "system" fn end<const CLASS: usize>(stream: Object) -> HRESULT {
    let _ = PASS.try_with(|pass| {
        let Ok(mut pass) = pass.try_borrow_mut() else {
            return;
        };
        if pass.stream == stream && !stream.is_null() {
            pass.stream = std::ptr::null_mut();
            // SAFETY: the pass's buffers, between the calls that gave them and this one.
            unsafe { mix(&pass, stream) };
        }
    });
    END.pass_on(CLASS, |target| {
        // SAFETY: as in `begin`.
        unsafe { std::mem::transmute::<usize, End>(target)(stream) }
    })
}

/// `pass` mixed down into its stream's ring.
///
/// # Safety
/// Its buffers hold `pass.frames` samples each, and nobody writes them now.
unsafe fn mix(pass: &Pass, stream: Object) {
    if !TAKING.load(Ordering::Acquire) {
        return;
    }
    PASSES.fetch_add(1, Ordering::Relaxed);
    LAST_FRAMES.store(pass.frames as u32, Ordering::Relaxed);
    LAST_OBJECTS.store(pass.count as u32, Ordering::Relaxed);
    if pass.odd {
        ODD.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // In another window, or on a loading screen, nothing is recorded.
    if !sight::at_the_game(Instant::now()) {
        return;
    }
    let now = clock();
    let Some(lane) = lane(stream, now) else {
        ODD.fetch_add(1, Ordering::Relaxed);
        return;
    };
    lane.ring.write(now, pass.frames, |place| {
        for buffer in &pass.buffers[..pass.count] {
            let [left, right] = buffer.sides;
            for frame in 0..pass.frames {
                // SAFETY: within the samples the caller vouches for.
                let sample = unsafe { buffer.samples.add(frame).read() };
                place.add(frame, [sample * left, sample * right]);
            }
        }
    });
}
