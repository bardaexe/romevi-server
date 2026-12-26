// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages' sound, taken on its way to the output while the game is recorded with sound
//! ([`take`]). It is taken here, in the host's own process, before Windows and before the level the
//! game sets: no other program's sound can be in it.
//!
//! `romevisoundsink` is a small GStreamer bin the engine's players pick as their output, since it
//! ranks above the real ones ([`register`]). It holds the output they would have picked ([`output`]), and
//! in front of it makes the sound 48 kHz stereo floats and looks at each buffer that goes by: while a recording
//! runs, it is copied into one of the rings the game gave ([`crate::sound`]). What the player hears is
//! the same buffers, never held up.
//!
//! The page's own level (an element's `volume` and `muted`) is applied behind that place: the engine's player
//! sets it on the real output inside, whatever is around it. So the copy is made as loud as that output is
//! at the moment ([`loudness`]). The level the game sets for all pages is not in it: that is the session's.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError, RwLock};

use gst::glib;
use gst::prelude::*;
use gst::subclass::prelude::*;

use crate::shm::clock;
use crate::sound::{LANES, Memory, RATE};

/// The bin's name in GStreamer.
pub const NAME: &str = "romevisoundsink";
/// Its class: an output for sound.
const CLASS: &str = "Sink/Audio";
/// The bytes of a sample.
const SAMPLE: usize = size_of::<f32>();

/// Where the sound goes while the game is recorded with it.
static TAKEN_TO: RwLock<Option<Arc<Memory>>> = RwLock::new(None);
/// Which sound has each ring: it is written only under its lock.
static HELD: [Mutex<Holder>; LANES] = [const { Mutex::new(Holder { sound: 0, last: 0 }) }; LANES];
/// The next sound's number; 0 is nobody.
static NEXT: AtomicU64 = AtomicU64::new(1);
/// A sound that gave nothing for this long (it stopped, or is paused) leaves its ring to another, in
/// [`clock`]'s nanoseconds.
const LEAVES_AFTER: u64 = 1_000_000_000;

/// The sound that has a ring, and when it last wrote.
struct Holder {
    sound: u64,
    last: u64,
}

/// It was said of this recording that more sounds play than it takes.
static SAID_FULL: AtomicBool = AtomicBool::new(false);

/// The pages' sound goes into `memory` too from now on; none ends it.
pub fn take(memory: Option<Memory>) {
    SAID_FULL.store(false, Ordering::Relaxed);
    *TAKEN_TO.write().unwrap_or_else(PoisonError::into_inner) = memory.map(Arc::new);
}

/// What the host says about it in `framework.log`: why the pages' sound cannot be recorded.
static NOTES: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn note(why: &str) {
    let text = format!("the pages' sound will not be in recordings of the game: {why}");
    let mut notes = NOTES.lock().unwrap_or_else(PoisonError::into_inner);
    if !notes.contains(&text) {
        notes.push(text);
    }
}

/// Notes since the last call, for the host to pass on.
pub fn notes() -> Vec<String> {
    std::mem::take(&mut *NOTES.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Puts the bin before the real outputs; why not, if it cannot be, is noted.
pub fn register() {
    if let Err(why) = put_first() {
        note(&why.to_string());
    }
}

fn put_first() -> Result<(), glib::Error> {
    gst::init()?;
    let failed = |why: &str| glib::Error::new(gst::CoreError::Failed, why);
    let best = outputs().first().map_or(0, |best| i32::from(best.rank()));
    let rank = gst::Rank::from(best.max(i32::from(gst::Rank::PRIMARY)) + 1);
    gst::Element::register(None, NAME, rank, SoundSink::static_type())
        .map_err(|error| failed(&error.to_string()))?;
    // Made once now: one that cannot be made would leave a page without its sound.
    gst::ElementFactory::make(NAME)
        .build()
        .ok()
        .and_then(|sink| sink.static_pad("sink"))
        .map(drop)
        .ok_or_else(|| failed("its output could not be made"))
}

/// GStreamer's outputs for sound, the best ranked first, without this one: as `autoaudiosink` tells
/// them ("Sink/Audio" in their class, also with "/Hardware" behind it).
fn outputs() -> Vec<gst::ElementFactory> {
    let kind = gst::ElementFactoryType::SINK | gst::ElementFactoryType::MEDIA_AUDIO;
    let mut outputs: Vec<_> = gst::ElementFactory::factories_with_type(kind, gst::Rank::MARGINAL)
        .into_iter()
        .filter(|factory| factory.name() != NAME)
        .filter(|factory| {
            let class = factory.metadata("klass").unwrap_or_default();
            class.contains("Sink") && class.contains("Audio")
        })
        .collect();
    outputs.sort_by_key(|factory| std::cmp::Reverse(i32::from(factory.rank())));
    outputs
}

/// Where the player hears it: the first of the outputs that opens on this PC now, whatever kind of
/// device that is; with none (nothing is connected), one that plays into nowhere at the right pace, so
/// that the page goes on and a recording has its sound all the same.
fn output() -> Result<gst::Element, glib::BoolError> {
    let opens = |sink: &gst::Element| {
        let opened = sink.set_state(gst::State::Ready).is_ok();
        let _ = sink.set_state(gst::State::Null);
        opened
    };
    let real = outputs()
        .iter()
        .filter_map(|factory| factory.create().build().ok())
        .find(opens);
    match real {
        Some(sink) => Ok(sink),
        None => gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .build(),
    }
}

/// How loud `output` plays now, for the page's sound that goes to it: 1 is as it comes. An output without a
/// level of its own gets the sound at the page's level already.
fn loudness(output: &gst::Element) -> f32 {
    let muted = output.has_property_with_type("mute", bool::static_type());
    if muted && output.property::<bool>("mute") {
        return 0.0;
    }
    if output.has_property_with_type("volume", f64::static_type()) {
        return output.property::<f64>("volume") as f32;
    }
    1.0
}

/// What the bin takes: any raw sound, which it converts.
fn any_sound() -> gst::Caps {
    gst::Caps::new_empty_simple("audio/x-raw")
}

/// What it looks at.
fn looked_at() -> gst::Caps {
    gst::Caps::builder("audio/x-raw")
        .field("format", "F32LE")
        .field("layout", "interleaved")
        .field("rate", RATE as i32)
        .field("channels", 2i32)
        .build()
}

glib::wrapper! {
    pub struct SoundSink(ObjectSubclass<imp::SoundSink>)
        @extends gst::Bin, gst::Element, gst::Object;
}

/// One page's sound, and the ring it had last while it is taken.
struct Lane {
    sound: u64,
    ring: Option<usize>,
}

impl Lane {
    fn new() -> Self {
        Self {
            sound: NEXT.fetch_add(1, Ordering::Relaxed),
            ring: None,
        }
    }

    /// The ring this sound goes into at `now`, held while the answer lives: its own, or one that nobody
    /// uses. None when all are in use.
    fn ring(&mut self, now: u64) -> Option<(usize, std::sync::MutexGuard<'static, Holder>)> {
        let own = self.ring.into_iter();
        for number in own.chain(0..LANES) {
            let mut holder = HELD[number].lock().unwrap_or_else(PoisonError::into_inner);
            let free = holder.sound == 0 || now.saturating_sub(holder.last) > LEAVES_AFTER;
            if holder.sound == self.sound || free {
                holder.sound = self.sound;
                holder.last = now;
                self.ring = Some(number);
                return Some((number, holder));
            }
        }
        None
    }

    /// `bytes` of samples went by, heard at `loudness`.
    fn went_by(&mut self, bytes: &[u8], loudness: impl FnOnce() -> f32) {
        let memory = TAKEN_TO
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let Some(memory) = memory else {
            return;
        };
        let now = clock();
        let Some((number, _held)) = self.ring(now) else {
            if !SAID_FULL.swap(true, Ordering::Relaxed) {
                note("some of it, as more sounds play at once than a recording takes");
            }
            return;
        };
        let (samples, _) = bytes.as_chunks::<SAMPLE>();
        let (frames, _) = samples.as_chunks::<2>();
        let loudness = loudness();
        // A ring holds a second; a buffer is far shorter, and one that is not is left out there.
        memory.lanes().rings[number].write(now, frames.len(), |place| {
            for (frame, pair) in frames.iter().enumerate() {
                place.add(
                    frame,
                    pair.map(|sample| f32::from_le_bytes(sample) * loudness),
                );
            }
        });
    }
}

impl Drop for Lane {
    fn drop(&mut self) {
        if let Some(number) = self.ring {
            let mut holder = HELD[number].lock().unwrap_or_else(PoisonError::into_inner);
            if holder.sound == self.sound {
                holder.sound = 0;
            }
        }
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct SoundSink;

    #[glib::object_subclass]
    impl ObjectSubclass for SoundSink {
        const NAME: &'static str = "RomeviSoundSink";
        type Type = super::SoundSink;
        type ParentType = gst::Bin;
    }

    impl SoundSink {
        /// The elements inside, in a row, and the bin's own way in.
        fn build(bin: &super::SoundSink) -> Result<(), glib::BoolError> {
            let made = |name: &str| gst::ElementFactory::make(name).build();
            let looked = gst::ElementFactory::make("capsfilter")
                .property("caps", looked_at())
                .build()?;
            let real = output()?;
            let row = [
                made("audioconvert")?,
                made("audioresample")?,
                looked.clone(),
                made("audioconvert")?,
                made("audioresample")?,
                real.clone(),
            ];
            bin.add_many(&row)?;
            gst::Element::link_many(&row)?;
            let pad = |element: &gst::Element, name: &str| {
                element
                    .static_pad(name)
                    .ok_or_else(|| glib::bool_error!("an element without its pad"))
            };
            let lane = Mutex::new(Lane::new());
            let real = real.downgrade();
            pad(&looked, "src")?.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
                if let Some(buffer) = info.buffer()
                    && let Ok(bytes) = buffer.map_readable()
                {
                    lane.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .went_by(&bytes, || real.upgrade().as_ref().map_or(1.0, loudness));
                }
                gst::PadProbeReturn::Ok
            });
            let template = bin
                .pad_template("sink")
                .ok_or_else(|| glib::bool_error!("no template"))?;
            let ghost =
                gst::GhostPad::from_template_with_target(&template, &pad(&row[0], "sink")?)?;
            bin.add_pad(&ghost)
        }
    }

    impl ObjectImpl for SoundSink {
        fn constructed(&self) {
            self.parent_constructed();
            let bin = self.obj();
            bin.set_element_flags(gst::ElementFlags::SINK);
            // Without its way in the players take the next output.
            if let Err(why) = Self::build(&bin) {
                note(&why.to_string());
            }
        }
    }

    impl GstObjectImpl for SoundSink {}

    impl ElementImpl for SoundSink {
        fn metadata() -> Option<&'static gst::subclass::ElementMetadata> {
            static METADATA: LazyLock<gst::subclass::ElementMetadata> = LazyLock::new(|| {
                gst::subclass::ElementMetadata::new(
                    "Output that can be recorded",
                    CLASS,
                    "Windows' output for sound, copied into a recording of the game while one runs",
                    "ROME VI",
                )
            });
            Some(&*METADATA)
        }

        fn pad_templates() -> &'static [gst::PadTemplate] {
            static TEMPLATES: LazyLock<Vec<gst::PadTemplate>> = LazyLock::new(|| {
                gst::PadTemplate::new(
                    "sink",
                    gst::PadDirection::Sink,
                    gst::PadPresence::Always,
                    &any_sound(),
                )
                .into_iter()
                .collect()
            });
            TEMPLATES.as_ref()
        }
    }

    impl BinImpl for SoundSink {}
}
