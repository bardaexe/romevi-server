// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The recordings under way and the orders waiting for the player: what [`super`] describes,
//! carried out.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use romevi_link::CaptureLink;
use romevi_session::Order;
use romevi_session::capture::Kind;
use romevi_session::packet::ToServer;
use romevi_session::record::{Ask, End, MAX_WHY};

use super::life::{Life, Now};
use super::screen::Recorder;
use super::upload::{self, Upload};
use super::voice;
use crate::pages::capture::{consent::Decision, sign};

/// The stop key: held for `super::life::STOP_HOLD`, it ends every recording. F10 (Windows' virtual
/// key code `VK_F10`).
const STOP_KEY: u32 = 0x79;
/// The stop key's name, as the sign shows it.
const STOP_KEY_NAME: &str = "F10";
/// The most orders kept waiting for the player's answer; past it, the newest is refused.
const MOST_ASKING: usize = 8;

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

    /// How it went wrong, if it did.
    fn broken(&self) -> Option<End> {
        match self {
            Source::Voice(clip) => clip.failed().then_some(End::Slow),
            Source::Screen(recorder) => recorder.broken(),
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

/// One recording under way.
struct Running {
    life: Life,
    source: Source,
}

#[derive(Default)]
struct State {
    /// Orders waiting for the player's answer.
    asking: Vec<Ask>,
    running: BTreeMap<u64, Running>,
    /// What goes to the server, oldest first.
    outbox: VecDeque<ToServer>,
    /// Since when the stop key is held.
    stop_held: Option<Instant>,
    /// The upload of the session, and its thread.
    upload: Option<(Arc<Upload>, Option<std::thread::JoinHandle<()>>)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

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
            Order::Record(ask) => asked(ask),
            Order::RecordStop(stop) => with(|state| end(state, stop.id, End::Stopped)),
            _ => {}
        }
    }
}

/// An order to record: asks the player's consent first.
fn asked(ask: &Ask) {
    if !ask.fits() {
        return with(|state| refuse(state, ask.id, "the order's words are too long"));
    }
    if !RECORDED.contains(&ask.kind) {
        return with(|state| refuse(state, ask.id, "this game does not record that"));
    }
    let decision = crate::pages::capture::want(ask.kind, ask.id, &ask.resource, &ask.reason);
    with(|state| match decision {
        Decision::Allowed(grant) => begin(state, ask, grant),
        Decision::Refused(why) => refuse(state, ask.id, why),
        Decision::Waiting if state.asking.len() < MOST_ASKING => state.asking.push(ask.clone()),
        Decision::Waiting => refuse(state, ask.id, "too many recordings were asked for at once"),
    });
}

/// The kinds this game records.
const RECORDED: [Kind; 2] = [Kind::Microphone, Kind::Screen];

/// The player's answers for the orders that waited for them.
fn answered(state: &mut State) {
    let decided = RECORDED
        .into_iter()
        .flat_map(crate::pages::capture::decided);
    for (want, decision) in decided.collect::<Vec<_>>() {
        let Some(at) = state.asking.iter().position(|ask| ask.id == want.id) else {
            continue;
        };
        let ask = state.asking.swap_remove(at);
        match decision {
            Decision::Allowed(grant) => begin(state, &ask, grant),
            Decision::Refused(why) => refuse(state, ask.id, why),
            Decision::Waiting => state.asking.push(ask),
        }
    }
}

/// Start recording `ask`, allowed as `grant`.
fn begin(state: &mut State, ask: &Ask, grant: crate::pages::capture::consent::Grant) {
    if state
        .running
        .values()
        .any(|running| running.source.kind() == ask.kind)
    {
        return refuse(state, ask.id, "the player is being recorded so already");
    }
    let source = match made(state, ask) {
        Ok(source) => source,
        Err(why) => return refuse(state, ask.id, &why),
    };
    let life = Life {
        started: Instant::now(),
        kept: grant == crate::pages::capture::consent::Grant::Kept,
    };
    state.running.insert(ask.id, Running { life, source });
    tracing::info!(
        "capture: recording {} of the {} for {}",
        ask.id,
        ask.kind.name(),
        ask.resource
    );
    state
        .outbox
        .push_back(ToServer::RecordStarted { id: ask.id });
    show(state);
}

/// What records `ask`: the microphone (voice must be on) or the screen; or why it cannot.
fn made(state: &mut State, ask: &Ask) -> Result<Source, String> {
    let upload = session_upload(state);
    match (ask.kind, ask.video) {
        (Kind::Screen, Some(video)) => Recorder::start(ask.id, video, upload).map(Source::Screen),
        (Kind::Microphone, None) => {
            if !crate::voice::running() {
                return Err("the player's voice is off".to_owned());
            }
            let clip = voice::Clip::start(ask.id, upload)
                .ok_or_else(|| "the recording could not be made".to_owned())?;
            crate::voice::record_to(Some(clip.clone()));
            Ok(Source::Voice(clip))
        }
        _ => Err("this game does not record that".to_owned()),
    }
}

/// The session's upload, its thread started on first use.
fn session_upload(state: &mut State) -> Arc<Upload> {
    let (upload, _) = state.upload.get_or_insert_with(|| {
        let upload = Arc::new(Upload::default());
        let thread = upload::start(Arc::clone(&upload));
        (upload, thread)
    });
    Arc::clone(upload)
}

/// Recording `id` ends, for `why`; the server is told.
fn end(state: &mut State, id: u64, why: End) {
    let Some(running) = state.running.remove(&id) else {
        return;
    };
    running.source.finish();
    if let Some((upload, _)) = &state.upload {
        upload.forget(id);
    }
    tracing::info!("capture: recording {id} ended ({})", why.word());
    state
        .outbox
        .push_back(ToServer::RecordEnded { id, end: why });
    show(state);
}

/// What the sign shows of the recordings under way.
fn show(state: &State) {
    let recording = |kind: Kind| {
        state
            .running
            .values()
            .any(|running| running.source.kind() == kind)
    };
    sign::set_recording(sign::Recording {
        microphone: recording(Kind::Microphone),
        screen: recording(Kind::Screen),
        stop_key: STOP_KEY_NAME,
    });
}

/// One input poll: the virtual keys held.
pub(crate) fn keys(held: &[u32], now: Instant) {
    with(|state| {
        let down = held.contains(&STOP_KEY);
        state.stop_held = match (down, state.stop_held) {
            (true, Some(since)) => Some(since),
            (true, None) => Some(now),
            (false, _) => None,
        };
    });
}

/// One frame at `now`: the answers the player gave, and the recordings that must end.
pub(crate) fn frame(now: Instant) {
    with(|state| {
        answered(state);
        let upload = state.upload.as_ref().map(|(upload, _)| Arc::clone(upload));
        let moment = |id: u64, source: &Source| Now {
            at: now,
            sign_drawn: sign::last_drawn(),
            stop_held: state.stop_held,
            still_allowed: crate::pages::capture::allows(source.kind()),
            voice_on: source.kind() != Kind::Microphone || crate::voice::running(),
            upload: upload
                .as_ref()
                .and_then(|upload| upload.broken(id))
                .or(source.broken()),
        };
        let ending: Vec<(u64, End)> = state
            .running
            .iter()
            .filter_map(|(id, running)| {
                Some((*id, running.life.ends(&moment(*id, &running.source))?))
            })
            .collect();
        for (id, why) in ending {
            end(state, id, why);
        }
    });
}

/// What goes to the server now: the recordings started, refused and ended; and the upload's
/// link, when it needs one (`link` makes it from the session's connection).
pub(crate) fn requests(link: impl FnOnce() -> CaptureLink) -> Vec<ToServer> {
    with(|state| {
        answered(state);
        if let Some((upload, _)) = &state.upload
            && upload.wants_link()
        {
            upload.give_link(link());
        }
        state.outbox.drain(..).collect()
    })
}

/// The session ended (or its seat was taken back): every recording ends, unsent, and the
/// upload stops.
pub(crate) fn clear() {
    let state = STATE.lock().unwrap_or_else(PoisonError::into_inner).take();
    let Some(state) = state else {
        return;
    };
    for running in state.running.into_values() {
        running.source.finish();
    }
    sign::set_recording(sign::Recording::default());
    if let Some((upload, thread)) = state.upload {
        upload.close();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }
}
