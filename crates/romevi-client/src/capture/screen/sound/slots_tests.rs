// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The places changed on Windows' own classes, with a stream of the test's own that stands for the
//! title's. It plays next to nothing ([`LEFT`] and the others). On a PC without an output there is
//! nothing to test, and it says so.

use super::*;
use crate::capture::screen::encoder::media_foundation::Com;
use crate::capture::screen::sound::{alone, pass, probe};
use crate::pages::capture::sight;
use std::time::Instant;
use windows::Win32::Media::Audio::{
    AudioObjectType, AudioObjectType_FrontCenter, AudioObjectType_FrontLeft,
    AudioObjectType_FrontRight, ISpatialAudioObject,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::core::HRESULT;

/// What the stand-in plays in front on the left, on the right and in the middle: −80 dB and less.
const LEFT: f32 = 0.0001;
const RIGHT: f32 = 0.0002;
const MIDDLE: f32 = 0.0004;
const SPEAKERS: [(AudioObjectType, f32); 3] = [
    (AudioObjectType_FrontLeft, LEFT),
    (AudioObjectType_FrontRight, RIGHT),
    (AudioObjectType_FrontCenter, MIDDLE),
];
/// How long Windows may take to want the next pass, in milliseconds.
const PATIENCE: u32 = 2000;
/// The passes of each part of the test.
const PASSES: usize = 5;

/// Stands for the title: a stream of static objects, played pass by pass.
pub(crate) struct Title {
    objects: Vec<(ISpatialAudioObject, f32)>,
    opened: probe::Opened,
}

impl Title {
    pub(crate) fn new() -> Option<Self> {
        let mask = AudioObjectType(SPEAKERS.iter().fold(0, |mask, (kind, _)| mask | kind.0));
        let device = probe::devices().ok()?.into_iter().next()?;
        let opened = probe::open(&device, mask).ok()?;
        // SAFETY: plain calls on the stream just made.
        unsafe {
            let objects = SPEAKERS
                .iter()
                .map(|(kind, level)| Ok((opened.stream.ActivateSpatialAudioObject(*kind)?, *level)))
                .collect::<windows::core::Result<_>>()
                .ok()?;
            opened.stream.Start().ok()?;
            Some(Self { objects, opened })
        }
    }

    /// `count` passes at the levels of [`SPEAKERS`].
    fn play(&self, count: usize) {
        for _ in 0..count {
            self.pass(|speaker, _| self.objects[speaker].1);
        }
    }

    /// One pass, as the title makes them: frame `frame` of speaker `speaker` is `sample(speaker,
    /// frame)`. How many frames it had.
    pub(crate) fn pass(&self, sample: impl Fn(usize, usize) -> f32) -> usize {
        // SAFETY: the documented order of calls; each buffer is filled as long as it is said to be,
        // between the beginning and the end of its pass.
        unsafe {
            WaitForSingleObject(*self.opened.event, PATIENCE);
            let (mut objects, mut frames) = (0, 0);
            let stream = &self.opened.stream;
            stream
                .BeginUpdatingAudioObjects(&mut objects, &mut frames)
                .unwrap();
            for (speaker, (object, _)) in self.objects.iter().enumerate() {
                let (mut data, mut bytes) = (std::ptr::null_mut(), 0);
                object.GetBuffer(&mut data, &mut bytes).unwrap();
                let length = bytes as usize / size_of::<f32>();
                let samples = std::slice::from_raw_parts_mut(data.cast::<f32>(), length);
                for (frame, out) in samples.iter_mut().enumerate() {
                    *out = sample(speaker, frame);
                }
            }
            stream.EndUpdatingAudioObjects().unwrap();
            frames as usize
        }
    }
}

/// The passes taken since the last time; each has to be what was played, mixed down.
fn taken() -> usize {
    let middle = MIDDLE * std::f32::consts::FRAC_1_SQRT_2;
    let mut passes = 0;
    pass::drain(|_, _, stereo| {
        passes += 1;
        for [left, right] in stereo.as_chunks::<2>().0 {
            assert!((left - LEFT - middle).abs() < 1e-7, "{left}");
            assert!((right - RIGHT - middle).abs() < 1e-7, "{right}");
        }
    });
    passes
}

fn function(place: usize) -> usize {
    // SAFETY: a place in Windows' loaded classes, read as one address.
    unsafe { AtomicUsize::from_ptr(place as *mut usize) }.load(Ordering::Acquire)
}

/// Another mod's function over the end of a pass, or its beginning: it calls what it found there.
static FOUND: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn another_end(stream: *mut c_void) -> HRESULT {
    CALLS.fetch_add(1, Ordering::Relaxed);
    let next = FOUND.load(Ordering::Acquire);
    // SAFETY: the function that stood in this place, with the caller's argument.
    unsafe { std::mem::transmute::<usize, pass::End>(next)(stream) }
}

unsafe extern "system" fn another_begin(
    stream: *mut c_void,
    objects: *mut u32,
    frames: *mut u32,
) -> HRESULT {
    CALLS.fetch_add(1, Ordering::Relaxed);
    let next = FOUND.load(Ordering::Acquire);
    // SAFETY: as above.
    unsafe { std::mem::transmute::<usize, pass::Begin>(next)(stream, objects, frames) }
}

/// The parts follow one another in one test: what stays in a place stays for the whole run.
#[test]
fn the_places_are_changed_for_the_recording_and_put_back() {
    let _alone = alone();
    let _seen = crate::pages::permissions::tests::ALONE
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let _com = Com::start();
    let (Ok(tables), Some(title)) = (probe::tables(), Title::new()) else {
        eprintln!("not tested: this PC has no output for spatial sound");
        return;
    };
    let places = [
        tables.object + GET_BUFFER_AT,
        tables.stream + BEGIN_AT,
        tables.stream + END_AT,
    ];
    let before = places.map(function);
    let play = |passes| {
        sight::polled(true, Instant::now());
        title.play(passes);
    };

    // A recording: every pass is taken as it was played, and then everything is as it was.
    let slots = Slots::change().unwrap();
    assert!(
        places
            .map(function)
            .iter()
            .zip(&before)
            .all(|(now, then)| now != then)
    );
    play(PASSES);
    assert_eq!(taken(), 0, "nothing before it begins");
    pass::take(true);
    play(PASSES);
    assert_eq!(taken(), PASSES);
    sight::polled(false, Instant::now());
    title.play(PASSES);
    assert_eq!(taken(), 0, "the player is in another window");
    // The end comes in the middle of a pass, and the next beginning too.
    let (mut objects, mut frames) = (0, 0);
    let stream = &title.opened.stream;
    // SAFETY: as in `Title::play`; a pass without buffers is allowed.
    unsafe {
        WaitForSingleObject(*title.opened.event, PATIENCE);
        stream
            .BeginUpdatingAudioObjects(&mut objects, &mut frames)
            .unwrap();
        drop(slots);
        assert_eq!(places.map(function), before, "as it was");
        stream.EndUpdatingAudioObjects().unwrap();
    }
    assert_eq!(taken(), 0);

    // The title opens its stream anew, as when the output changes: the classes are the same.
    let title = Title::new().unwrap();
    let play = |passes| {
        sight::polled(true, Instant::now());
        title.play(passes);
    };
    let slots = Slots::change().unwrap();
    play(PASSES);
    assert_eq!(taken(), PASSES);

    // Another mod finds ours, we put back what was there, and it goes in over that: it goes on calling
    // ours. When ours goes in over it, the calls come back to ours, which ends the round.
    let [_, begin, end] = places;
    FOUND.store(function(begin), Ordering::Release);
    drop(slots);
    let another = another_begin as pass::Begin as usize;
    assert!(swap(begin, before[1], another));
    let slots = Slots::change().unwrap();
    play(PASSES);
    assert_eq!(
        (taken(), CALLS.swap(0, Ordering::Relaxed)),
        (PASSES, PASSES)
    );
    drop(slots);
    assert_eq!(function(begin), another, "what we found is back");
    assert!(swap(begin, another, before[1]));

    // Another mod's function over ours while a recording runs: ours stays under it, is never put in
    // again, and the next recording has every pass once.
    let slots = Slots::change().unwrap();
    let ours = function(end);
    FOUND.store(ours, Ordering::Release);
    let another = another_end as pass::End as usize;
    assert!(swap(end, ours, another));
    play(PASSES);
    assert_eq!(taken(), PASSES);
    drop(slots);
    assert_eq!(function(end), another);
    let slots = Slots::change().unwrap();
    assert_eq!(function(end), another, "not changed again");
    play(PASSES);
    assert_eq!(taken(), PASSES);
    assert_eq!(CALLS.swap(0, Ordering::Relaxed), 2 * PASSES);
    drop(slots);
    pass::take(false);
    play(PASSES);
    assert_eq!(taken(), 0, "only passed on");
    assert!(swap(end, another, ours));
}

#[test]
fn a_place_or_a_function_that_is_not_as_expected_is_left_alone() {
    let own = [0usize; 1];
    let place = own.as_ptr() as usize;
    assert!(checked(place, 1).is_err(), "not in a module");
    assert!(checked(place + 1, 1).is_err(), "not a place");
    static STANDS: AtomicUsize = AtomicUsize::new(1);
    let place = STANDS.as_ptr() as usize;
    let odd = checked(place, 2).unwrap_err();
    assert!(odd.contains("outside every module"), "{odd}");
    assert_eq!(checked(place, 1), Ok(1), "ours already");
    // A function of this program's, in a place of this program's.
    let here = another_end as pass::End as usize;
    STANDS.store(here, Ordering::Release);
    assert_eq!(checked(place, 2), Ok(here));
}
