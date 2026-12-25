// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The assets thread (`romevi-assets`): on the seat's asset files stream it asks what the running
//! resources stream every few seconds, downloads what the cache lacks (resumed where it
//! stopped), and places the files for the game. It never touches the game: the main thread gives
//! the placed files to it.

use super::consent::{self, Launcher, Question};
use super::place::{Mount, Placed};
use romevi_link::asset_cache::AssetCache;
use romevi_link::asset_fetch::{AssetFetch, WRONG_IN_A_ROW, fetch_index};
use romevi_session::assets::state::Failure;
use romevi_session::assets::{AssetIndex, Kind};
use romevi_session::{Duplex, Error, Files};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

/// How often the running resources' assets are asked for again.
const LIST_EVERY: Duration = Duration::from_secs(5);
/// How often progress is said while downloading.
const PROGRESS_EVERY: Duration = Duration::from_millis(500);
/// How long the thread sleeps between looks at its stop flag while it waits.
const NAP: Duration = Duration::from_millis(100);

/// What the game was started with (`ROMEVI_ASSETS`: `never`, else downloads are allowed). It
/// decides without a launcher to ask, or with an older one ([`super::consent`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consent {
    Allowed,
    Declined,
}

/// What the thread brought.
#[derive(Debug)]
pub enum Fetched {
    /// What the running resources stream now: `(key, kind, registers)` and the total size.
    Listed(Vec<(String, Kind, bool)>, u64),
    /// Bytes in the cache of the total.
    Progress(u64, u64),
    /// Every file is in the cache and placed.
    Placed(Vec<Placed>),
    /// The assets were refused here, and why.
    Failed(Failure),
    /// The stream ended, and why; the thread stopped.
    Ended(Error),
}

/// The running thread. Dropping it stops it after the piece it is fetching.
pub struct Fetcher {
    fetched: mpsc::Receiver<Fetched>,
    stop: Arc<AtomicBool>,
}

/// What the thread works with.
pub struct Work {
    pub cache: AssetCache,
    pub mount: Mount,
    pub consent: Consent,
}

impl Fetcher {
    /// Start the thread: `open` opens the asset files stream (on the thread).
    pub fn start<S: Duplex + Send + 'static>(
        open: impl FnOnce() -> Result<Files<S>, Error> + Send + 'static,
        work: Work,
    ) -> std::io::Result<Self> {
        let (send, fetched) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("romevi-assets".into())
            .spawn(move || {
                let ended = match open() {
                    Ok(mut files) => run(&mut files, work, &send, &stopped),
                    Err(error) => error,
                };
                let _ = send.send(Fetched::Ended(ended));
            })?;
        Ok(Self { fetched, stop })
    }

    /// A thread that said why it ended, and ended.
    #[cfg(test)]
    pub(super) fn ended(error: Error) -> Self {
        let (send, fetched) = mpsc::channel();
        let _ = send.send(Fetched::Ended(error));
        Self {
            fetched,
            stop: Arc::default(),
        }
    }

    /// What the thread brought, if anything waits. Once it ended, its end, every time.
    pub fn take(&self) -> Option<Fetched> {
        match self.fetched.try_recv() {
            Ok(fetched) => Some(fetched),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Fetched::Ended(Error::Io(
                std::io::ErrorKind::UnexpectedEof.into(),
            ))),
        }
    }
}

impl Drop for Fetcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The thread's loop, until the stream ends or it is stopped: why it ended.
fn run<S: Duplex>(
    files: &mut Files<S>,
    mut work: Work,
    send: &mpsc::Sender<Fetched>,
    stop: &AtomicBool,
) -> Error {
    let mut done: Option<String> = None;
    // The launcher is asked before the files of an index are taken.
    let mut ask = consent::Pipe::asker();
    // How often in a row files of the index did not match their hashes.
    let mut wrong = 0u32;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Error::Io(std::io::ErrorKind::Interrupted.into());
        }
        let listed = match fetch_index(files) {
            Ok(listed) => listed,
            Err(error) => match error.failure() {
                Some(failure) => {
                    let _ = send.send(Fetched::Failed(failure));
                    None
                }
                None => return Error::Io(std::io::Error::other(error.to_string())),
            },
        };
        let version = listed.as_ref().map(|(hash, _)| hash.clone());
        if version != done {
            let result = match listed {
                Some((_, index)) => one_index(files, &mut work, &mut ask, &index, send, stop),
                None => {
                    let _ = send.send(Fetched::Listed(Vec::new(), 0));
                    let _ = send.send(Fetched::Placed(Vec::new()));
                    Ok(())
                }
            };
            match result {
                Ok(()) => wrong = 0,
                Err(Some(failure)) => {
                    let _ = send.send(Fetched::Failed(failure));
                    // A part of an earlier run may have been broken: what is missing now is asked
                    // for anew, and the player with it when it is more than they agreed to.
                    wrong += 1;
                    if failure == Failure::Hash && wrong < WRONG_IN_A_ROW {
                        continue;
                    }
                    wrong = 0;
                }
                Err(None) => return Error::Io(std::io::ErrorKind::ConnectionAborted.into()),
            }
            done = version;
        }
        let waited = Instant::now();
        while waited.elapsed() < LIST_EVERY && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(NAP);
        }
    }
}

/// Whether this game may take the files of `fetch`, and download those it lacks: asked through the
/// launcher, the state staying `downloading` at the bytes there meanwhile. `Err(None)`: the thread
/// was stopped.
fn allowed(
    before: bool,
    ask: &mut Option<Box<dyn Launcher>>,
    fetch: &AssetFetch,
    send: &mpsc::Sender<Fetched>,
    stop: &AtomicBool,
) -> Result<bool, Option<Failure>> {
    let (bytes, total) = fetch.progress();
    let Some(launcher) = ask.as_mut().filter(|_| total > 0) else {
        return Ok(before);
    };
    if bytes < total {
        let _ = send.send(Fetched::Progress(bytes, total));
    }
    let (missing, files) = fetch.missing();
    let question = Question {
        total,
        missing,
        files,
        loaded: consent::loaded_here(),
    };
    let mut nap = || std::thread::sleep(NAP);
    consent::settle(launcher.as_mut(), before, &question, stop, &mut nap).ok_or(None)
}

/// Download and place what `index` needs: `Err(Some)` refused here, `Err(None)` the stream
/// ended or the thread was stopped.
fn one_index<S: Duplex>(
    files: &mut Files<S>,
    work: &mut Work,
    ask: &mut Option<Box<dyn Launcher>>,
    index: &AssetIndex,
    send: &mpsc::Sender<Fetched>,
    stop: &AtomicBool,
) -> Result<(), Option<Failure>> {
    let listed: Vec<(String, Kind, bool)> = index
        .files()
        .map(|(_, file)| {
            let registers = romevi_session::assets::kind::extension_of(file.leaf())
                .is_some_and(|extension| extension.registers);
            (file.game_key(), file.kind, registers)
        })
        .collect();
    let _ = send.send(Fetched::Listed(listed, index.size()));
    let mut fetch = AssetFetch::new(index, &mut work.cache);
    let before = work.consent == Consent::Allowed;
    if !allowed(before, ask, &fetch, send, stop)? {
        return Err(Some(Failure::Declined));
    }
    let mut said = Instant::now();
    while !fetch.finished() {
        if stop.load(Ordering::Relaxed) {
            return Err(None);
        }
        // A refusal says why; a lost stream (no failure) ends the thread.
        let had = fetch.received();
        let step = fetch.step(&mut work.cache, files);
        consent::loaded(fetch.received() - had);
        step.map_err(|error| error.failure())?;
        if said.elapsed() >= PROGRESS_EVERY {
            said = Instant::now();
            let (bytes, total) = fetch.progress();
            let _ = send.send(Fetched::Progress(bytes, total));
        }
    }
    let _ = work.cache.save();
    let mut placed = Vec::new();
    for (_, file) in index.files() {
        match work.mount.place(&mut work.cache, file) {
            Ok(one) => placed.push(one),
            Err(error) => {
                tracing::warn!("assets: {} could not be placed: {error}", file.path);
                return Err(Some(error.failure()));
            }
        }
    }
    let _ = send.send(Fetched::Placed(placed));
    Ok(())
}
