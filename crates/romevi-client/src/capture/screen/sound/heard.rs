// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A recording's sound while pictures come: what each source wrote, laid on the picture's clock and
//! encoded into the recording's second track.

use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

use romevi_nui::shm::clock;
use romevi_nui::sound::{LANES, Memory, Reader};
use romevi_session::mp4::Writer;
use romevi_session::screen::{SOUND_RATE, TIMESCALE};

use super::slots::Slots;
use super::timeline::{Kind, MS, Timeline};
use super::voices::Voices;
use super::{SoundEncoder, pass};
use crate::capture::screen::encoder::media_foundation::Com;
use crate::pages::capture::sight;

/// The sources, each at its place in the [`Timeline`]: the title's streams, the others' voices, the
/// player's own, the pages'.
const OTHERS: usize = pass::STREAMS;
const OWN: usize = OTHERS + 1;
const PAGES: usize = OWN + 1;
const SOURCES: usize = PAGES + LANES;

/// How long after it is written each source is heard, in frames: a pass of the title's waits in
/// Windows' buffer, a voice's frame behind up to three others, a page's sound in its output. About so
/// much, not measured: with them the sound is within a few hundredths of a second of the picture.
const TITLE_HEARD: i64 = 40 * MS;
const VOICE_HEARD: i64 = 80 * MS;
const PAGE_HEARD: i64 = 100 * MS;
/// How old sound is when it goes out: nothing older is still to come.
const SETTLED: i64 = 300 * MS;
/// Without a pass of the title's this long, its classes are looked for again, at most every
/// [`LOOK_EVERY`].
const QUIET: Duration = Duration::from_secs(1);
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// The units an encoder may hold back; one that gives nothing for more is broken.
const HELD_BACK: u64 = 20;
/// Microseconds a second.
const MICROS: i128 = 1_000_000;

/// `at` as the rings count: microseconds of [`clock`]'s.
pub(super) fn moment(at: Instant) -> u64 {
    let now = clock();
    let micros = |since: Duration| u64::try_from(since.as_micros()).unwrap_or(u64::MAX);
    match at.checked_duration_since(Instant::now()) {
        Some(ahead) => now.saturating_add(micros(ahead)),
        None => now.saturating_sub(micros(at.elapsed())),
    }
}

/// The frame of the recording heard at `at`, when its first picture was at `begun` (both as the rings
/// count). A time that cannot be is far before it, and left out.
fn frame_at(begun: u64, at: u64) -> i64 {
    let since = i128::from(at) - i128::from(begun);
    i64::try_from(since * i128::from(SOUND_RATE) / MICROS).unwrap_or(i64::MIN / 2)
}

/// The title's places put back and its passes not taken any more, whatever becomes of the rest.
struct Title {
    // Goes last: the places are put back while the passes are not taken.
    slots: Slots,
}

impl Drop for Title {
    fn drop(&mut self) {
        pass::take(false);
    }
}

/// The pages' rings, while the host copies what they play into them.
struct Pages {
    memory: Arc<Memory>,
    readers: [Reader; LANES],
    /// Whether the player was at the game when it was last looked at.
    seen: bool,
}

impl Pages {
    /// None when there is no memory: the pages' sound is left out.
    fn listen() -> Option<Self> {
        let memory = match Memory::create() {
            Ok(memory) => Arc::new(memory),
            Err(error) => {
                tracing::warn!("capture: the pages' sound is not recorded: {error}");
                return None;
            }
        };
        let readers = std::array::from_fn(|lane| Reader::new(&memory.lanes().rings[lane]));
        crate::pages::host::record_sound(Some(Arc::clone(&memory)));
        Some(Self {
            memory,
            readers,
            seen: true,
        })
    }

    /// What they played since the last time, to `put`: the ring, when, and left and right in turn. The
    /// host does not know whether the player is at the game (`at_the_game`, now): what came since the
    /// last look goes in only if they were there at both ends.
    fn drain(&mut self, at_the_game: bool, mut put: impl FnMut(usize, u64, &[f32])) {
        let kept = std::mem::replace(&mut self.seen, at_the_game) && at_the_game;
        let rings = &self.memory.lanes().rings;
        for (lane, (reader, ring)) in self.readers.iter_mut().zip(rings).enumerate() {
            reader.drain(ring, |at, stereo| {
                if kept {
                    put(lane, at, stereo);
                }
            });
        }
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        crate::pages::host::record_sound(None);
    }
}

/// What is taken while pictures come.
struct Sources {
    /// When the first picture was, as the rings count.
    begun: u64,
    voices: Voices,
    pages: Option<Pages>,
    /// The passes seen when the title's were last known to come, and when that was.
    passes: (u64, Instant),
    looked: Instant,
}

/// A recording's sound.
pub(in crate::capture::screen) struct Sound {
    sources: Option<Sources>,
    title: Title,
    timeline: Timeline<SOURCES>,
    encoder: Box<dyn SoundEncoder>,
    /// The units given to the encoder, and those it gave.
    units: (u64, u64),
    _reading: MutexGuard<'static, ()>,
    // After everything that uses it.
    _com: Com,
}

impl Sound {
    /// One with `encoder`, on places changed (`slots`) by the only one who reads the title's sound.
    pub(super) fn new(
        encoder: Box<dyn SoundEncoder>,
        slots: Slots,
        reading: MutexGuard<'static, ()>,
        com: Com,
    ) -> Self {
        Self {
            sources: None,
            title: Title { slots },
            timeline: Timeline::new(),
            encoder,
            units: (0, 0),
            _reading: reading,
            _com: com,
        }
    }

    /// The encoder replaced by what `with` makes of it.
    #[cfg(test)]
    pub(super) fn keep(
        &mut self,
        with: impl FnOnce(Box<dyn SoundEncoder>) -> Box<dyn SoundEncoder>,
    ) {
        struct Nothing;
        impl SoundEncoder for Nothing {
            fn unit(&mut self, _stereo: &[i16]) -> Result<Vec<Vec<u8>>, String> {
                Ok(Vec::new())
            }
            fn end(&mut self) -> Vec<Vec<u8>> {
                Vec::new()
            }
        }
        self.encoder = with(std::mem::replace(&mut self.encoder, Box::new(Nothing)));
    }

    /// The recording's first picture was at `at`: sound is taken from now on.
    pub(in crate::capture::screen) fn begin(&mut self, at: Instant) {
        if self.sources.is_some() {
            return;
        }
        pass::take(true);
        self.sources = Some(Sources {
            begun: moment(at),
            voices: Voices::listen(),
            pages: Pages::listen(),
            passes: (0, at),
            looked: at,
        });
    }

    /// What was heard by `now` into `writer`: called at least every few hundred milliseconds. An error
    /// ends the sound.
    pub(in crate::capture::screen) fn pump(
        &mut self,
        now: Instant,
        writer: &mut Writer,
    ) -> Result<(), String> {
        let Some(until) = self.gather(now) else {
            return Ok(());
        };
        while let Some(unit) = self.timeline.take(until - SETTLED) {
            self.encode(&unit, writer)?;
        }
        Ok(())
    }

    /// The recording ends with the picture at `ticks`: the sound up to there.
    pub(in crate::capture::screen) fn finish(
        mut self,
        ticks: u64,
        writer: &mut Writer,
    ) -> Result<(), String> {
        self.gather(Instant::now());
        let end = ticks * u64::from(SOUND_RATE) / u64::from(TIMESCALE);
        let end = i64::try_from(end).unwrap_or(0);
        while let Some(unit) = self.timeline.take_last(end) {
            self.encode(&unit, writer)?;
        }
        for unit in self.encoder.end() {
            write(writer, unit)?;
        }
        self.log();
        Ok(())
    }

    /// Everything the sources wrote onto the timeline, and the frame that is heard at `now`. None before
    /// the first picture.
    fn gather(&mut self, now: Instant) -> Option<i64> {
        let sources = self.sources.as_mut()?;
        let begun = sources.begun;
        let timeline = std::cell::RefCell::new(&mut self.timeline);
        let put = |source: usize, kind: Kind, heard: i64, at: u64, stereo: &[f32]| {
            let clock = frame_at(begun, at).saturating_add(heard);
            timeline.borrow_mut().put(source, kind, clock, stereo);
        };
        pass::drain(|stream, at, stereo| put(stream, Kind::Steady, TITLE_HEARD, at, stereo));
        sources.voices.drain(
            |at, stereo| put(OTHERS, Kind::Loose, VOICE_HEARD, at, stereo),
            |at, stereo| put(OWN, Kind::Loose, VOICE_HEARD, at, stereo),
        );
        if let Some(pages) = &mut sources.pages {
            pages.drain(sight::at_the_game(now), |lane, at, stereo| {
                put(PAGES + lane, Kind::Loose, PAGE_HEARD, at, stereo);
            });
        }
        sources.look(now, &mut self.title.slots);
        Some(frame_at(begun, moment(now)))
    }

    fn encode(&mut self, unit: &[i16], writer: &mut Writer) -> Result<(), String> {
        let units = self.encoder.unit(unit)?;
        self.units.0 += 1;
        self.units.1 += units.len() as u64;
        if self.units.0 > self.units.1 + HELD_BACK {
            return Err("its encoder gives nothing".to_owned());
        }
        units.into_iter().try_for_each(|unit| write(writer, unit))
    }

    /// How it went, in the log.
    fn log(&self) {
        let taken = pass::taken();
        let voices = self
            .sources
            .as_ref()
            .map(|sources| sources.voices.left_out());
        tracing::info!(
            "capture: a recording's sound: {} passes of {} streams ({} frames and {} objects in the \
             last), {} left out; {} of the voices' frames left out",
            taken.passes,
            taken.streams,
            taken.frames,
            taken.objects,
            taken.left_out,
            voices.unwrap_or(0)
        );
    }
}

fn write(writer: &mut Writer, unit: Vec<u8>) -> Result<(), String> {
    writer
        .push_sound(unit)
        .map_err(|_| "a unit of sound was larger than a part".to_owned())
}

impl Sources {
    /// The title plays, but none of its passes came for a while: its classes may be others than those
    /// found (another output, spatial sound switched on), so they are looked for again.
    fn look(&mut self, now: Instant, slots: &mut Slots) {
        let passes = pass::passes();
        if passes != self.passes.0 {
            self.passes = (passes, now);
        }
        let quiet = now.saturating_duration_since(self.passes.1) >= QUIET;
        if !quiet || now.saturating_duration_since(self.looked) < LOOK_EVERY {
            return;
        }
        self.looked = now;
        if let Err(why) = slots.look_again() {
            tracing::info!("capture: the game's sound is not heard: {why}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_page_plays_while_the_player_is_away_is_left_out() {
        let memory = Arc::new(Memory::create().unwrap());
        let mut pages = Pages {
            readers: std::array::from_fn(|lane| Reader::new(&memory.lanes().rings[lane])),
            memory: Arc::clone(&memory),
            seen: true,
        };
        let mut heard = |at_the_game: bool| {
            memory.lanes().rings[2].write_stereo(1, &[0.5; 4]);
            let mut lanes = Vec::new();
            pages.drain(at_the_game, |lane, _, _| lanes.push(lane));
            lanes
        };
        assert_eq!(heard(true), [2]);
        assert!(heard(false).is_empty(), "they left meanwhile");
        assert!(heard(true).is_empty(), "they came back meanwhile");
        assert_eq!(heard(true), [2]);
    }

    #[test]
    fn a_time_that_cannot_be_is_far_from_the_recording() {
        assert_eq!(frame_at(1_000_000, 1_500_000), 24_000);
        assert_eq!(frame_at(1_000_000, 500_000), -24_000);
        assert!(frame_at(1, u64::MAX) > 1 << 40);
    }
}
