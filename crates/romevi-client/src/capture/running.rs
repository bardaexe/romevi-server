// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The recordings under way and the orders that wait to start: what [`super`] describes, carried out.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use romevi_link::CaptureLink;
use romevi_session::Order;
use romevi_session::capture::Kind;
use romevi_session::packet::ToServer;
use romevi_session::permission::Refusal;
use romevi_session::record::{Ask, End, MAX_WHY};

use super::life::{Life, Now};
use super::screen::Recorder;
use super::upload::{self, Upload};
use super::voice;
use crate::pages::capture::{listed, sight};
use crate::pages::permissions::{self, Standing};
use crate::pages::screen_grab;

/// How long the launcher has to say what is allowed, and to list a recording, before it is refused.
const PATIENCE: Duration = Duration::from_secs(10);
/// How much longer the encoder may take to prove itself, on a PC the game keeps busy. The server waits half a
/// minute for the game's answer.
const ENCODER_PATIENCE: Duration = Duration::from_secs(15);
/// Why a recording is refused when the launcher does not list it.
const NOT_LISTED: &str = "the player's launcher did not list the recording";
/// Why a recording of the game is refused when the game presents nothing.
const NO_PICTURE: &str = "the game shows no picture yet";
/// Why a recording of the voice is refused.
const VOICE_OFF: &str = "the player's voice is off";
/// Why it is when the microphone the player chose (or Windows' default, if they chose none) is not
/// there: no other one is taken in its place.
const NO_MICROPHONE: &str = "the player's microphone is not connected";

/// What a recording under way records.
enum Source {
    Voice(Arc<voice::Clip>),
    Screen(Recorder),
}

impl Source {
    fn kind(&self) -> Kind {
        match self {
            Source::Voice(_) => Kind::Microphone,
            Source::Screen(_) => Kind::Screen,
        }
    }

    /// How it went wrong by `now`, if it did.
    fn broken(&self, now: Instant) -> Option<End> {
        match self {
            Source::Voice(clip) => clip.broken(),
            Source::Screen(recorder) => recorder.broken(now),
        }
    }

    /// It ends: its last parts are queued.
    fn finish(self) {
        match self {
            Source::Voice(clip) => {
                crate::voice::record_to(None);
                clip.finish();
            }
            Source::Screen(recorder) => recorder.finish(),
        }
    }
}

/// A recording that has not started: the launcher has not said yet that it is allowed or does not
/// list it yet, or its encoder is being tried, beside the game.
struct Starting {
    ask: Ask,
    since: Instant,
    /// Of a recording of the game, once the player allows it.
    recorder: Option<Recorder>,
}

impl Starting {
    /// It does not start: an encoder being tried and a microphone looked for are let go.
    fn give_up(self) {
        if self.ask.kind == Kind::Microphone {
            crate::voice::record_to(None);
        }
        if let Some(recorder) = self.recorder {
            recorder.finish();
        }
    }
}

/// One recording under way.
struct Running {
    life: Life,
    source: Source,
}

#[derive(Default)]
struct State {
    starting: Vec<Starting>,
    running: BTreeMap<u64, Running>,
    /// The server was told on this connection that the player's voice may be recorded.
    recordable: bool,
    /// What goes to the server, oldest first.
    outbox: VecDeque<ToServer>,
    /// The upload of the session; its thread ends once it is closed.
    upload: Option<Arc<Upload>>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// No face still shows speech that began before the game was to be recorded.
static FACES_STILL: AtomicBool = AtomicBool::new(true);

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    let mut state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    work(state.get_or_insert_with(State::default))
}

fn refuse(state: &mut State, id: u64, why: &str) {
    tracing::info!("capture: the server's recording {id} was not made: {why}");
    state.outbox.push_back(ToServer::RecordRefused {
        id,
        why: why.chars().take(MAX_WHY).collect(),
    });
}

/// The server's recording orders, from the session thread.
pub(crate) fn receive(orders: &[Order]) {
    for order in orders {
        match order {
            Order::Record(ask) => asked(ask, crate::pages::compose::takes_nothing()),
            Order::RecordStop(stop) => with(|state| end(state, stop.id, End::Stopped)),
            _ => {}
        }
    }
}

/// An order to record: it starts once the player's launcher says they allow it and lists it
/// ([`settle`]). `impossible` is why this game takes no picture at all, if it takes none.
fn asked(ask: &Ask, impossible: Option<&str>) {
    with(|state| {
        if !ask.fits() {
            return refuse(state, ask.id, "this game does not record that");
        }
        if ask.kind == Kind::Microphone && !crate::voice::running() {
            return refuse(state, ask.id, VOICE_OFF);
        }
        if ask.kind == Kind::Screen
            && let Some(why) = impossible
        {
            return refuse(state, ask.id, why);
        }
        let under_way = state
            .running
            .values()
            .map(|running| running.source.kind())
            .chain(state.starting.iter().map(|starting| starting.ask.kind));
        if under_way.into_iter().any(|kind| kind == ask.kind) {
            return refuse(state, ask.id, "the player is being recorded so already");
        }
        state.starting.push(Starting {
            ask: *ask,
            since: Instant::now(),
            recorder: None,
        });
    });
}

/// Where a recording that has not started is.
enum Step {
    Waits,
    Starts,
    Fails(String),
}

/// What becomes of `starting` at `now`: the player allows it, its encoder proves itself, then their
/// launcher lists it. The game waits for none of it.
fn step(starting: &mut Starting, upload: &Arc<Upload>, now: Instant) -> Step {
    let Ask {
        id,
        kind,
        video,
        sound,
    } = starting.ask;
    let patience = match &starting.recorder {
        Some(_) => PATIENCE + ENCODER_PATIENCE,
        None => PATIENCE,
    };
    let late = now.saturating_duration_since(starting.since) >= patience;
    match permissions::standing(kind.name()) {
        Standing::Refused(why) => return Step::Fails(why.words(kind.words())),
        Standing::Unknown if late => {
            return Step::Fails(Refusal::NoLauncher.words(kind.words()));
        }
        Standing::Unknown => return Step::Waits,
        Standing::Allowed => {}
    }
    if kind == Kind::Microphone {
        if !crate::voice::running() {
            return Step::Fails(VOICE_OFF.to_owned());
        }
        match crate::voice::recording_microphone() {
            Some(true) => {}
            None if !late => return Step::Waits,
            Some(false) | None => return Step::Fails(NO_MICROPHONE.to_owned()),
        }
    }
    if kind == Kind::Screen && !FACES_STILL.load(Ordering::Relaxed) {
        return Step::Waits;
    }
    if let Some(video) = video {
        let recorder = match &starting.recorder {
            Some(recorder) => recorder,
            None => {
                let Some(shown) = screen_grab::shown_since(starting.since) else {
                    return if late {
                        Step::Fails(NO_PICTURE.to_owned())
                    } else {
                        Step::Waits
                    };
                };
                match Recorder::start(id, shown, (video, sound), Arc::clone(upload)) {
                    Ok(recorder) => starting.recorder.insert(recorder),
                    Err(why) => return Step::Fails(why),
                }
            }
        };
        match recorder.ready() {
            Some(Ok(_)) => {}
            Some(Err(why)) => return Step::Fails(why),
            None if late => {
                return Step::Fails("the video encoder did not start in time".to_owned());
            }
            None => return Step::Waits,
        }
    }
    if listed::shown(id) {
        Step::Starts
    } else if late {
        Step::Fails(NOT_LISTED.to_owned())
    } else {
        listed::list(id, kind, now);
        Step::Waits
    }
}

/// The recordings that have not started: those that may now do, and those that cannot are refused.
fn settle(state: &mut State, now: Instant) {
    if state.starting.is_empty() {
        return;
    }
    let upload = session_upload(state);
    for mut starting in std::mem::take(&mut state.starting) {
        let id = starting.ask.id;
        match step(&mut starting, &upload, now) {
            Step::Waits => state.starting.push(starting),
            Step::Starts => commence(state, starting, now),
            Step::Fails(why) => {
                listed::unlist(id);
                starting.give_up();
                refuse(state, id, &why);
            }
        }
    }
}

/// `starting` records from `now` on, and the server is told.
fn commence(state: &mut State, starting: Starting, now: Instant) {
    let ask = starting.ask;
    let mut silent = None;
    let source = match starting.recorder {
        Some(recorder) => {
            silent = recorder.ready().and_then(Result::ok).flatten();
            recorder.go();
            Source::Screen(recorder)
        }
        None => {
            let upload = session_upload(state);
            let Some(clip) = voice::Clip::start(ask.id, upload) else {
                listed::unlist(ask.id);
                crate::voice::record_to(None);
                return refuse(state, ask.id, "the recording could not be made");
            };
            crate::voice::record_to(Some(clip.clone()));
            Source::Voice(clip)
        }
    };
    let life = Life {
        started: now,
        seen: now,
    };
    state.running.insert(ask.id, Running { life, source });
    tracing::info!("capture: recording {} of the {}", ask.id, ask.kind.name());
    if let Some(why) = &silent {
        tracing::info!("capture: recording {} has no sound: {why}", ask.id);
    }
    state.outbox.push_back(ToServer::RecordStarted {
        id: ask.id,
        silent: silent.map(|why| why.chars().take(MAX_WHY).collect()),
    });
}

/// The session's upload, its thread started on first use.
fn session_upload(state: &mut State) -> Arc<Upload> {
    let upload = state.upload.get_or_insert_with(|| {
        let upload = Arc::new(Upload::default());
        upload::start(Arc::clone(&upload));
        upload
    });
    Arc::clone(upload)
}

/// Recording `id` ends, for `why`; the server is told.
fn end(state: &mut State, id: u64, why: End) {
    listed::unlist(id);
    if let Some(at) = state.starting.iter().position(|one| one.ask.id == id) {
        let starting = state.starting.swap_remove(at);
        starting.give_up();
        return refuse(state, id, "it was stopped before it started");
    }
    let Some(running) = state.running.remove(&id) else {
        return;
    };
    running.source.finish();
    if let Some(upload) = &state.upload {
        upload.forget(id);
    }
    tracing::info!("capture: recording {id} ended ({})", why.word());
    state
        .outbox
        .push_back(ToServer::RecordEnded { id, end: why });
}

/// Whether the player allows this server their microphone: their own voice is then in recordings of
/// their game, and in those of others who hear them.
fn own_allowed() -> bool {
    permissions::standing(Kind::Microphone.name()) == Standing::Allowed
}

/// One frame at `now`: the recordings that may start, and those that must end.
pub(crate) fn frame(now: Instant) {
    with(|state| {
        super::screen::own_voice(own_allowed());
        settle(state, now);
        let upload = state.upload.clone();
        let at_the_game = sight::at_the_game(now);
        let voice_on = crate::voice::running();
        let mut ending = Vec::new();
        for (id, running) in &mut state.running {
            let broken = upload.as_ref().and_then(|upload| upload.broken(*id));
            let kind = running.source.kind();
            let standing = permissions::standing(kind.name());
            // A launcher that says nothing any more allows nothing any more.
            let unsaid = (standing == Standing::Unknown).then_some(End::Failed);
            let moment = Now {
                at: now,
                at_the_game,
                launcher: listed::over(*id, now).or(unsaid),
                still_allowed: !matches!(standing, Standing::Refused(_)),
                voice_on: kind != Kind::Microphone || voice_on,
                upload: broken.or(running.source.broken(now)),
            };
            ending.extend(running.life.ends(&moment).map(|why| (*id, why)));
        }
        for (id, why) in ending {
            end(state, id, why);
        }
    });
}

/// What goes to the server now: the recordings started, refused and ended; and the upload's
/// link, when it needs one (`link` makes it from the session's connection).
pub(crate) fn requests(link: impl FnOnce() -> CaptureLink) -> Vec<ToServer> {
    with(|state| {
        if let Some(upload) = &state.upload
            && upload.wants_link()
        {
            upload.give_link(link());
        }
        // Off until said: a yes, and one taken back.
        let on = own_allowed();
        if std::mem::replace(&mut state.recordable, on) != on {
            state.outbox.push_back(ToServer::VoiceRecordable { on });
        }
        state.outbox.drain(..).collect()
    })
}

/// Whether the game's picture is recorded for a server, or about to be: faces then show only speech that
/// is in the recording.
pub(crate) fn films() -> bool {
    let state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    state.as_ref().is_some_and(|state| {
        let starting = state
            .starting
            .iter()
            .any(|one| one.ask.kind == Kind::Screen);
        let mut under_way = state.running.values();
        starting || under_way.any(|one| one.source.kind() == Kind::Screen)
    })
}

/// Whether every face that talked before is `still` again: a recording of the picture starts only then.
pub(crate) fn faces_are(still: bool) {
    FACES_STILL.store(still, Ordering::Relaxed);
}

/// Whether anything is recorded for a server, or about to be.
pub(crate) fn holds() -> bool {
    let state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    state
        .as_ref()
        .is_some_and(|state| !state.starting.is_empty() || !state.running.is_empty())
}

/// The session ended (or its seat was taken back): every recording ends, unsent, and the
/// upload stops.
pub(crate) fn clear() {
    super::screen::own_voice(false);
    let state = STATE.lock().unwrap_or_else(PoisonError::into_inner).take();
    let Some(state) = state else {
        return;
    };
    for starting in state.starting {
        listed::unlist(starting.ask.id);
        starting.give_up();
    }
    for (id, running) in state.running {
        listed::unlist(id);
        running.source.finish();
    }
    // Its thread may still wait for the server to take a part: nobody waits for that.
    if let Some(upload) = state.upload {
        upload.close();
    }
}

#[cfg(test)]
mod start_tests {
    use super::*;
    use crate::pages::permissions::tests::{ALONE, heard};
    use crate::pages::screen_grab::Shown;

    #[test]
    fn a_game_without_its_drawing_refuses_at_once_and_says_why() {
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        with(|state| *state = State::default());
        let ask = Ask {
            id: 10,
            kind: Kind::Screen,
            video: Some(Default::default()),
            sound: true,
        };
        asked(&ask, Some("no drawing"));
        let (told, waits) = with(|state| (state.outbox.pop_front(), state.starting.len()));
        let refused = ToServer::RecordRefused {
            id: 10,
            why: "no drawing".to_owned(),
        };
        assert_eq!((told, waits), (Some(refused), 0));
    }

    /// A mouth that still moves for speech before the recording is not in its first picture.
    #[test]
    fn a_recording_of_the_game_waits_until_every_face_is_still() {
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let screen = Kind::Screen.name();
        heard(&[screen], &[screen]);
        let mut starting = Starting {
            ask: Ask {
                id: 9,
                kind: Kind::Screen,
                video: Some(Default::default()),
                sound: true,
            },
            since: Instant::now(),
            recorder: None,
        };
        let upload = Arc::new(Upload::default());
        faces_are(false);
        let waits = step(&mut starting, &upload, Instant::now());
        faces_are(true);
        assert!(matches!(waits, Step::Waits) && starting.recorder.is_none());
        permissions::clear();
    }

    /// As a mod the drawing is in no present of its own accord: the first recording has to ask for one.
    #[test]
    fn a_recording_asks_for_a_present_before_it_starts_and_waits_for_it() {
        let _drawing = crate::pages::compose::FRAME_COUNT
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let screen = Kind::Screen.name();
        heard(&[screen], &[screen]);
        let start = Instant::now();
        let hdr = Shown {
            width: 1920,
            height: 1080,
            hdr: true,
        };
        // What a present long ago showed does not count.
        screen_grab::want(None);
        let _ = screen_grab::wanted(hdr, 0, start);
        let ordered = start + Duration::from_secs(60);
        let mut starting = Starting {
            ask: Ask {
                id: 11,
                kind: Kind::Screen,
                video: Some(Default::default()),
                sound: true,
            },
            since: ordered,
            recorder: None,
        };
        let upload = Arc::new(Upload::default());
        assert!(!screen_grab::needs_a_present(ordered));
        assert!(matches!(step(&mut starting, &upload, ordered), Step::Waits));
        assert!(screen_grab::needs_a_present(ordered), "asked for");
        // It comes, and says what the game shows now.
        let _ = screen_grab::wanted(hdr, 0, ordered);
        assert!(!screen_grab::needs_a_present(ordered), "one is enough");
        let next = step(&mut starting, &upload, ordered);
        assert!(matches!(next, Step::Fails(why) if why.contains("HDR")));
        // None ever comes: it is refused in the end.
        starting.since = ordered + PATIENCE;
        let late = starting.since + PATIENCE;
        let next = step(&mut starting, &upload, late);
        assert!(matches!(next, Step::Fails(why) if why == NO_PICTURE));
        let _ = screen_grab::wanted(hdr, 0, late);
        permissions::clear();
    }
}

#[cfg(all(test, windows))]
#[path = "running_tests.rs"]
mod tests;
