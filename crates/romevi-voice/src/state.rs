// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game and the voice workers share: the player's settings, the talk key, where
//! everyone is, how this game hears each other player (as its resources' scripts set it), what
//! the voice counted, and a status to show. Every call takes a short lock and
//! returns; nothing here waits on a device or the network, so the game's own threads may call it
//! freely.
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use crate::{
    effects::Table,
    microphone::{Kept, Lost},
    speech::{self, LastHeard, Spoken},
    stages::{Capturing, HeardSink, RecordSink},
};
use romevi_session::datagram::voice::{DEFAULT_VOLUME, MAX_VOLUME};

/// How long a scene counts once set: after this the workers act as if there were none.
pub const SCENE_FRESH: Duration = Duration::from_secs(2);
/// How long one report of the talk key and the game's focus counts: a game that stops polling
/// its input cannot leave the microphone open.
pub const TALK_LEASE: Duration = Duration::from_millis(250);
/// A speaker counts as talking this long after their last frame.
pub const STILL_TALKING: Duration = Duration::from_millis(400);
/// A speaker speaks right now within this of a frame of theirs: a few frames, so that one that comes late
/// is no pause.
pub const SPEAKS_NOW: Duration = Duration::from_millis(120);
/// Both volumes' default: as captured and as sent.
pub const DEFAULT_PERCENT: u16 = 100;

/// The highest level a status shows: a frame at full scale.
const FULL_LEVEL: u8 = 100;
/// The most speakers remembered as heard lately; one more pushes out the one heard longest ago.
const MAX_HEARD: usize = 64;
/// The most other players this game keeps a muting or a volume for (every other player a server
/// can seat); past it a new one is refused.
pub const MAX_LOCAL_HEARING: usize = romevi_session::PLAYER_CEILING;

/// How this game hears one other player, as its resources' scripts set it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hearing {
    /// Not played at all.
    pub muted: bool,
    /// How loud, in percent (0 to 200).
    pub volume: u8,
}

impl Default for Hearing {
    fn default() -> Self {
        Self {
            muted: false,
            volume: DEFAULT_VOLUME,
        }
    }
}

/// Where the listener is and where the voices are, as the game sees it now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    /// The listener's position, in metres.
    pub position: [f32; 3],
    /// The way the listener faces in the horizontal plane (x, y), unit length; `[0, 0]` when
    /// unknown, and every voice is then heard in the middle.
    pub facing: [f32; 2],
    /// Each speaker the game can place, by player id.
    pub speakers: HashMap<u64, [f32; 3]>,
}

/// How the player talks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Only while the talk key is held.
    #[default]
    PushToTalk,
    /// Whenever the player speaks, while the game shows that the microphone listens.
    OpenMicrophone,
}

/// A device the player chose: its system id and its name, as the launcher listed them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

/// The player's voice settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub mode: Mode,
    /// The microphone's volume, in percent.
    pub microphone_percent: u16,
    /// Other players' voices' volume, in percent.
    pub volume_percent: u16,
    /// Background noise is taken out of the player's speech.
    pub noise_suppression: bool,
    /// The microphone; none: Windows' default.
    pub input: Option<Choice>,
    /// The speakers; none: Windows' default.
    pub output: Option<Choice>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::PushToTalk,
            microphone_percent: DEFAULT_PERCENT,
            volume_percent: DEFAULT_PERCENT,
            noise_suppression: true,
            input: None,
            output: None,
        }
    }
}

/// What the game's input says, each time it polls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Talk {
    /// The talk key is down for the game (not for a page, not before the game was in front).
    pub key_held: bool,
    /// The game is in front and its own menu is not open.
    pub in_front: bool,
}

/// What the microphone is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Capture {
    #[default]
    Idle,
    Opening,
    /// Capturing; the frame's peak level, 0 to 100.
    Recording(u8),
    Unavailable,
}

/// The sign the game shows over its picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    /// Speech goes out now.
    Talking,
    /// The open microphone listens.
    Listening,
}

/// A snapshot for the game to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// Voice is running.
    pub enabled: bool,
    /// The player's speech is going out now.
    pub transmitting: bool,
    /// The talk key is held.
    pub held: bool,
    pub capture: Capture,
    /// A line for the player.
    pub message: String,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            enabled: false,
            transmitting: false,
            held: false,
            capture: Capture::Idle,
            message: "Voice is off.".to_owned(),
        }
    }
}

/// What the voice counted since it was made; each only grows.
#[derive(Default)]
pub struct Counters {
    pub(crate) captured: AtomicU64,
    pub(crate) sent: AtomicU64,
    pub(crate) send_failed: AtomicU64,
    pub(crate) received: AtomicU64,
    pub(crate) unreadable: AtomicU64,
    pub(crate) late: AtomicU64,
    pub(crate) concealed: AtomicU64,
    pub(crate) speakers_heard: AtomicU64,
}

/// [`Counters`] read at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counted {
    /// Frames the microphone gave.
    pub captured: u64,
    /// Frames of speech sent.
    pub sent: u64,
    /// Frames that could not be sent.
    pub send_failed: u64,
    /// Frames of others received.
    pub received: u64,
    /// Datagrams that were not voice frames, or not ones that could be decoded.
    pub unreadable: u64,
    /// Frames of others that came too late, or after a newer one.
    pub late: u64,
    /// Frames of others that were lost and filled in.
    pub concealed: u64,
    /// Speakers heard for the first time in a while.
    pub speakers_heard: u64,
}

impl Counted {
    /// What was counted since `earlier`.
    pub fn since(&self, earlier: &Counted) -> Counted {
        Counted {
            captured: self.captured.saturating_sub(earlier.captured),
            sent: self.sent.saturating_sub(earlier.sent),
            send_failed: self.send_failed.saturating_sub(earlier.send_failed),
            received: self.received.saturating_sub(earlier.received),
            unreadable: self.unreadable.saturating_sub(earlier.unreadable),
            late: self.late.saturating_sub(earlier.late),
            concealed: self.concealed.saturating_sub(earlier.concealed),
            speakers_heard: self.speakers_heard.saturating_sub(earlier.speakers_heard),
        }
    }

    /// Whether nothing was counted.
    pub fn is_empty(&self) -> bool {
        *self == Counted::default()
    }
}

impl Counters {
    pub(crate) fn add(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn read(&self) -> Counted {
        let get = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        Counted {
            captured: get(&self.captured),
            sent: get(&self.sent),
            send_failed: get(&self.send_failed),
            received: get(&self.received),
            unreadable: get(&self.unreadable),
            late: get(&self.late),
            concealed: get(&self.concealed),
            speakers_heard: get(&self.speakers_heard),
        }
    }
}

#[derive(Default)]
struct Inner {
    status: Status,
    scene: Option<(Instant, Arc<Scene>)>,
    settings: Settings,
    /// Rises with each change of the settings.
    revision: u64,
    talk: Talk,
    /// When the game last said how the talk key and its focus are; none since voice started.
    renewed: Option<Instant>,
    /// The game drew the voice's sign lately.
    badge_shown: bool,
    /// What was last heard of each speaker.
    heard: HashMap<u64, LastHeard>,
    /// How this game hears other players, where a script changed it.
    hearing: HashMap<u64, Hearing>,
    /// The effects the server defined.
    effects: Arc<Table>,
    /// Counts starts and stops, so a worker still winding down after a stop cannot change
    /// what the next run shows.
    run: u64,
    /// Where a recording of the microphone goes, while one is under way.
    recording: Option<Arc<dyn RecordSink>>,
    /// The microphone that recording keeps to.
    recording_from: Kept,
    /// Where a recording of the game takes voices from, while one with sound is under way.
    heard_sink: Option<Arc<dyn HeardSink>>,
    /// The microphone the player's own voice comes from in that recording.
    own_from: Kept,
    /// When the player's own speech last went into it.
    own_kept: Option<Instant>,
    /// When a voice last went out with the player's own frames.
    own_voice: Option<Instant>,
}

/// The state the game and the voice workers share.
#[derive(Default)]
pub struct Voice {
    inner: Mutex<Inner>,
    counters: Counters,
}

impl Voice {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The talk key and the game's focus, as the game's input poll says at `now`. Each report
    /// counts for [`TALK_LEASE`]. Letting go of the key stops sending at once.
    pub fn set_talk(&self, talk: Talk, now: Instant) {
        let mut inner = self.lock();
        inner.renewed = Some(now);
        let status = &mut inner.status;
        if talk.key_held && !status.held && status.enabled {
            status.capture = Capture::Opening;
        }
        if !talk.key_held && status.held {
            status.transmitting = false;
            status.capture = Capture::Idle;
        }
        status.held = talk.key_held;
        inner.talk = talk;
    }

    /// Whether the game drew the voice's sign lately: the open microphone listens only then.
    pub fn set_badge_shown(&self, shown: bool) {
        self.lock().badge_shown = shown;
    }

    /// The player's settings. True when they changed (the revision rises).
    pub fn set_settings(&self, settings: Settings) -> bool {
        let mut inner = self.lock();
        if inner.settings == settings {
            return false;
        }
        inner.settings = settings;
        inner.revision = inner.revision.wrapping_add(1);
        true
    }

    /// The player's settings, and their revision.
    pub fn settings(&self) -> (Settings, u64) {
        let inner = self.lock();
        (inner.settings.clone(), inner.revision)
    }

    /// Where everyone is now.
    pub fn update_scene(&self, scene: Scene) {
        self.lock().scene = Some((Instant::now(), Arc::new(scene)));
    }

    /// The game no longer knows where the listener is. The talk key is left alone: losing the
    /// position must not let go of a held microphone.
    pub fn clear_scene(&self) {
        self.lock().scene = None;
    }

    pub fn status(&self) -> Status {
        self.lock().status.clone()
    }

    /// What the voice counted since it was made.
    pub fn counters(&self) -> Counted {
        self.counters.read()
    }

    pub(crate) fn counting(&self) -> &Counters {
        &self.counters
    }

    /// The sign to show at `now`: talking while speech goes out, listening while the open
    /// microphone may send; none otherwise.
    pub fn sign(&self, now: Instant) -> Option<Sign> {
        let inner = self.lock();
        if !inner.status.enabled {
            return None;
        }
        if inner.status.transmitting {
            return Some(Sign::Talking);
        }
        let open = inner.settings.mode == Mode::OpenMicrophone;
        (open && inner.talk.in_front && leased(&inner, now)).then_some(Sign::Listening)
    }

    /// How this game hears `speaker`.
    pub fn hearing(&self, speaker: u64) -> Hearing {
        self.lock()
            .hearing
            .get(&speaker)
            .copied()
            .unwrap_or_default()
    }

    /// Changes how this game hears `speaker`. False when the volume is out of bounds, the
    /// speaker is no player, or [`MAX_LOCAL_HEARING`] players are kept already.
    pub fn set_hearing(&self, speaker: u64, hearing: Hearing) -> bool {
        if speaker == 0 || hearing.volume > MAX_VOLUME {
            return false;
        }
        let mut inner = self.lock();
        if hearing == Hearing::default() {
            inner.hearing.remove(&speaker);
            return true;
        }
        if inner.hearing.len() >= MAX_LOCAL_HEARING && !inner.hearing.contains_key(&speaker) {
            return false;
        }
        inner.hearing.insert(speaker, hearing);
        true
    }

    /// Every player this game hears otherwise than by default.
    pub(crate) fn hearings(&self) -> HashMap<u64, Hearing> {
        self.lock().hearing.clone()
    }

    /// The game left its server: how it heard that server's players goes.
    pub fn forget_hearing(&self) {
        self.lock().hearing.clear();
    }

    /// The effects the server defined, in place of those it had.
    pub fn set_effects(&self, table: Table) {
        self.lock().effects = Arc::new(table);
    }

    /// The effects the server defined.
    pub fn effects(&self) -> Arc<Table> {
        Arc::clone(&self.lock().effects)
    }

    /// The game left its server: that server's effects go.
    pub fn forget_effects(&self) {
        self.set_effects(Table::default());
    }

    /// The speakers with a frame within [`STILL_TALKING`] of `now`.
    pub fn heard_recently(&self, now: Instant) -> Vec<u64> {
        let inner = self.lock();
        let mut ids: Vec<u64> = inner
            .heard
            .iter()
            .filter(|(_, last)| now.saturating_duration_since(last.at) < STILL_TALKING)
            .map(|(id, _)| *id)
            .collect();
        ids.sort_unstable();
        ids
    }

    /// The other players whose voice this game plays now: a frame of theirs was played within
    /// [`STILL_TALKING`] of `now`, so a pause between words is no stop. In ascending order. None
    /// while the player turned everyone's voice off. Who is muted here, out of earshot or turned
    /// down to nothing is never played, so never listed.
    pub fn talking_here(&self, now: Instant) -> Vec<u64> {
        if self.lock().settings.volume_percent == 0 {
            return Vec::new();
        }
        self.heard_recently(now)
    }

    /// Whether the player's own voice goes out at `now`: the fact the talking sign shows.
    pub fn talking_self(&self, now: Instant) -> bool {
        self.sign(now) == Some(Sign::Talking)
    }

    /// The speakers whose speech plays right now ([`SPEAKS_NOW`]), in order, each with whether it goes
    /// into the recording of the game under way; not those who only hold their talk key. None while the
    /// player turned everyone's voice off.
    pub fn speaking(&self, now: Instant) -> Vec<(u64, bool)> {
        let inner = self.lock();
        if inner.settings.volume_percent == 0 {
            return Vec::new();
        }
        let mut speaking: Vec<_> = inner
            .heard
            .iter()
            .filter(|(_, last)| now.saturating_duration_since(last.at) < SPEAKS_NOW)
            .filter(|(_, last)| speech::goes_on(last.voice, now))
            .map(|(id, last)| (*id, last.recorded))
            .collect();
        speaking.sort_unstable();
        speaking
    }

    /// Whether the player's own speech goes out right now, and whether it goes into the recording of
    /// the game under way.
    pub fn speaking_self(&self, now: Instant) -> Option<bool> {
        if self.sign(now) != Some(Sign::Talking) {
            return None;
        }
        let (kept, voice) = {
            let inner = self.lock();
            (inner.own_kept, inner.own_voice)
        };
        if !speech::goes_on(voice, now) {
            return None;
        }
        Some(kept.is_some_and(|at| now.saturating_duration_since(at) < SPEAKS_NOW))
    }

    /// The frame `spoken` was played at `now`.
    pub(crate) fn heard(&self, spoken: Spoken, now: Instant) {
        let speaker = spoken.speaker;
        let mut inner = self.lock();
        if inner.heard.len() >= MAX_HEARD && !inner.heard.contains_key(&speaker) {
            let oldest = inner
                .heard
                .iter()
                .min_by_key(|(_, last)| last.at)
                .map(|(id, _)| *id);
            if let Some(oldest) = oldest {
                inner.heard.remove(&oldest);
            }
        }
        let last = LastHeard::after(inner.heard.get(&speaker), spoken, now);
        inner.heard.insert(speaker, last);
    }

    /// The scene, if it was set less than [`SCENE_FRESH`] before `now`.
    pub(crate) fn fresh_scene(&self, now: Instant) -> Option<Arc<Scene>> {
        let inner = self.lock();
        let (at, scene) = inner.scene.as_ref()?;
        (now.saturating_duration_since(*at) < SCENE_FRESH).then(|| Arc::clone(scene))
    }

    /// The player's own speech went into the recording of the game at `now`.
    pub(crate) fn own_kept(&self, now: Instant) {
        self.lock().own_kept = Some(now);
    }

    /// A voice went out with the player's own frame captured at `now`.
    pub(crate) fn own_voice(&self, now: Instant) {
        self.lock().own_voice = Some(now);
    }

    /// How the microphone should capture at `now`; none while it should be closed: voice is
    /// off, the game is not in front, its input went quiet, or neither the key is held nor the
    /// open microphone listens with its sign shown.
    pub(crate) fn capturing(&self, now: Instant) -> Option<Capturing> {
        let inner = self.lock();
        let talk = inner.talk;
        let open = inner.settings.mode == Mode::OpenMicrophone && inner.badge_shown;
        let live = inner.status.enabled && talk.in_front && leased(&inner, now);
        let wanted = live && (talk.key_held || open);
        // A recording keeps the microphone open without the key while it listens, and sends
        // nothing live.
        let recording = inner.status.enabled
            && inner
                .recording
                .as_ref()
                .is_some_and(|sink| sink.listens(now));
        (wanted || recording).then(|| Capturing {
            key_held: wanted && talk.key_held,
            open_microphone: wanted && open,
            noise_suppression: inner.settings.noise_suppression,
            microphone_percent: inner.settings.microphone_percent,
        })
    }

    /// Whether the microphone a recording would take is there (the one the player chose, else
    /// Windows' default); none until the capture worker said so, a moment after the first call.
    /// Nothing is opened. The recording set next ([`Self::set_recording`]) keeps to it.
    pub fn recording_microphone(&self) -> Option<bool> {
        let mut inner = self.lock();
        if inner.recording_from == Kept::Open {
            inner.recording_from = Kept::Asked;
        }
        match &inner.recording_from {
            Kept::One(there) => Some(there.is_some()),
            Kept::Open | Kept::Asked => None,
        }
    }

    /// Whether the capture worker is asked which microphone a recording would take.
    pub(crate) fn microphone_asked(&self) -> bool {
        self.lock().recording_from == Kept::Asked
    }

    /// The capture worker's answer.
    pub(crate) fn microphone_named(&self, named: Option<String>) {
        let mut inner = self.lock();
        if inner.recording_from == Kept::Asked {
            inner.recording_from = Kept::One(named);
        }
    }

    /// Where a recording of the microphone goes from now on; none ends it. The microphone is open
    /// while it listens (and voice is on), whether or not the player talks.
    pub fn set_recording(&self, sink: Option<Arc<dyn RecordSink>>) {
        let mut inner = self.lock();
        if sink.is_none() {
            inner.recording_from = Kept::Open;
        }
        inner.recording = sink;
    }

    /// Whether anything is recorded that the player's microphone may be in: the capture worker
    /// then says which one it is with every frame.
    pub(crate) fn records(&self) -> bool {
        let inner = self.lock();
        inner.recording.is_some() || inner.heard_sink.is_some()
    }

    /// Where a recording of the microphone `named` goes now, if one is under way. When it is not
    /// that recording's own microphone (none: a stand-in for it, or it is not there), the
    /// recording is lost.
    pub(crate) fn recording_from(&self, named: Option<&str>) -> Option<Arc<dyn RecordSink>> {
        let mut inner = self.lock();
        let sink = inner.recording.clone()?;
        if inner.recording_from.takes(named) {
            return Some(sink);
        }
        inner.recording = None;
        drop(inner);
        sink.lost(Lost::Microphone);
        None
    }

    /// Where a recording of the game gets the voices from now on; none ends it. What the player hears and
    /// sends does not change with it.
    pub fn set_heard_sink(&self, sink: Option<Arc<dyn HeardSink>>) {
        let mut inner = self.lock();
        inner.own_from = Kept::Open;
        inner.own_kept = None;
        inner.heard_sink = sink;
    }

    /// Where the player's own voice from the microphone `named` goes for a recording of the game,
    /// if one is under way and that is the player's own microphone.
    pub(crate) fn own_sink(&self, named: Option<&str>) -> Option<Arc<dyn HeardSink>> {
        let mut inner = self.lock();
        let sink = inner.heard_sink.clone()?;
        inner.own_from.takes(named).then_some(sink)
    }

    /// Where the voices go for a recording of the game, if one is under way.
    pub(crate) fn heard_sink(&self) -> Option<Arc<dyn HeardSink>> {
        self.lock().heard_sink.clone()
    }

    /// One captured frame at peak `level`: whether speech `went` out with it.
    pub(crate) fn sending(&self, run: u64, level: u8, went: bool) {
        let mut inner = self.lock();
        if inner.run != run || !inner.status.enabled {
            return;
        }
        inner.status.capture = Capture::Recording(level.min(FULL_LEVEL));
        inner.status.transmitting = went;
    }

    /// The microphone closed: nothing goes out.
    pub(crate) fn idle(&self, run: u64) {
        let mut inner = self.lock();
        if inner.run == run && inner.status.capture != Capture::Unavailable {
            inner.status.capture = Capture::Idle;
            inner.status.transmitting = false;
        }
    }

    /// The microphone failed: nothing goes out until the talk key is pressed again.
    pub(crate) fn capture_failed(&self, run: u64, message: String) {
        let mut inner = self.lock();
        if inner.run == run {
            inner.status.capture = Capture::Unavailable;
            inner.status.transmitting = false;
            inner.status.message = message;
            if let Some(sink) = inner.recording.take() {
                sink.lost(Lost::Failed);
            }
        }
    }

    pub(crate) fn say(&self, run: u64, message: String) {
        let mut inner = self.lock();
        if inner.run == run {
            inner.status.message = message;
        }
    }

    /// Voice starts: enabled, with `message` to show. Returns the run's number.
    pub(crate) fn started(&self, message: String) -> u64 {
        let mut inner = self.lock();
        inner.run = inner.run.wrapping_add(1);
        inner.status.enabled = true;
        inner.status.message = message;
        inner.run
    }

    /// Voice stops: nothing is held, sent or placed any more.
    pub(crate) fn stopped(&self) {
        let mut inner = self.lock();
        inner.run = inner.run.wrapping_add(1);
        inner.scene = None;
        inner.heard.clear();
        inner.status = Status::default();
    }
}

/// Whether the game's last report of its input still counts at `now`.
fn leased(inner: &Inner, now: Instant) -> bool {
    inner
        .renewed
        .is_some_and(|at| now.saturating_duration_since(at) < TALK_LEASE)
}

/// The peak level of a frame of samples in −1 to 1, 0 to 100.
pub(crate) fn level(samples: &[f32]) -> u8 {
    let peak = samples
        .iter()
        .filter(|sample| sample.is_finite())
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    (peak.min(1.0) * f32::from(FULL_LEVEL)) as u8
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
