// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Keeping the pages (NUI) of the server's resources up to date: which resources have a page
//! (read on the session thread), downloading what is missing on a thread of its own over the
//! connection's files stream (`romevi-files`), and carrying what the server and the pages say
//! to each other. The files stream's bytes go after everything else on the connection, so a
//! page being downloaded never holds up the game's requests, the server's pushes or the
//! players' state. The server's packets all come this way (pushed, [`deliver`]), so the natives
//! it runs here and their answers do too.
use romevi_link::Connection;
use romevi_link::nui_cache::{Page, UiCache};
use romevi_session::{
    Duplex, Error, Files,
    packet::{ToClient, ToServer},
};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// How often the list of running resources is read again.
const LIST_EVERY: Duration = Duration::from_secs(5);
/// How long after the files stream ended it is opened again.
const OPEN_AGAIN: Duration = Duration::from_secs(1);

pub struct Pages {
    cache: Option<UiCache>,
    listed: Option<Instant>,
    /// Running resources by the version last asked for.
    seen: BTreeMap<String, String>,
    /// The thread that downloads, while its files stream lasts.
    files: Option<Fetcher>,
    /// When it was last started.
    started: Option<Instant>,
    /// The server's streamed assets, on a files stream of their own.
    assets: crate::assets::Assets,
}

impl Pages {
    /// `home` is the ROME VI folder, `server` the address the cache is kept under.
    pub fn new(home: Option<&std::path::Path>, server: &str) -> Self {
        let cache = home.and_then(|home| match UiCache::new(home, server) {
            Ok(cache) => Some(cache),
            Err(error) => {
                tracing::warn!("pages (NUI) are off: their cache cannot be made: {error}");
                None
            }
        });
        Self {
            cache,
            listed: None,
            seen: BTreeMap::new(),
            files: None,
            started: None,
            assets: crate::assets::Assets::new(home.map(std::path::Path::to_path_buf)),
        }
    }

    /// The connection was lost and taken back (or joined again): the server starts over with this
    /// game, so its pages do too (each is loaded anew, from the files kept here), and the files
    /// stream (the old connection's) is gone.
    pub fn reconnected(&mut self) {
        crate::pages::host::release_focus();
        crate::natives::clear();
        crate::ingame::mailbox::reconnected();
        unload_all();
        self.restart();
        self.started = None;
        self.assets.reconnected();
    }

    /// The game left: no page stays.
    pub fn close(&mut self) {
        self.files = None;
        crate::natives::clear();
        crate::ingame::mailbox::reconnected();
        unload_all();
        crate::gfx::clear();
    }

    /// The files thread is let go; every running page is looked at again with the next one.
    fn restart(&mut self) {
        self.files = None;
        self.listed = None;
        self.seen.clear();
    }

    /// One turn, after a synchronisation: what the files thread brought, and the list of
    /// running resources now and then. It never waits for a download. Errors are the
    /// connection's.
    pub fn turn(&mut self, connection: &mut Connection) -> Result<(), Error> {
        self.talk(connection)?;
        self.assets.turn(connection)?;
        if self.cache.is_none() {
            return Ok(());
        }
        self.collect();
        let Some(cache) = &self.cache else {
            return Ok(());
        };
        if self.files.is_none() && self.started.is_none_or(|at| at.elapsed() >= OPEN_AGAIN) {
            self.started = Some(Instant::now());
            let link = connection.files_link();
            match Fetcher::start(move || link.open(), cache.clone()) {
                Ok(fetcher) => {
                    self.files = Some(fetcher);
                    self.listed = None;
                    self.seen.clear();
                }
                Err(error) => tracing::warn!("pages (NUI): the files thread: {error}"),
            }
        }
        let Some(files) = &self.files else {
            return Ok(());
        };
        if self.listed.is_none_or(|at| at.elapsed() >= LIST_EVERY) {
            self.listed = Some(Instant::now());
            let running: BTreeMap<String, String> = connection
                .resources()?
                .into_iter()
                .map(|info| (info.name, info.version_hash))
                .collect();
            let shown = crate::pages::host::pages();
            for resource in shown.keys() {
                if !running.contains_key(resource) {
                    crate::pages::host::unload(resource);
                }
            }
            for resource in self.seen.keys() {
                if !running.contains_key(resource) {
                    crate::gfx::gone(resource);
                }
            }
            for (name, version) in &running {
                // The framework's own pages' names are not a resource's to take.
                if self.seen.get(name) != Some(version)
                    && !crate::pages::host::is_framework_page(name)
                {
                    files.ask(name, shown.get(name).cloned());
                }
            }
            self.seen = running;
        }
        Ok(())
    }

    /// What the files thread brought since the last turn: pages to show or to take away.
    fn collect(&mut self) {
        let Some(files) = &self.files else {
            return;
        };
        while let Some(fetched) = files.take() {
            match fetched {
                Fetched::Page(page) => {
                    // The game movies come with the page's files; the page host never sees them.
                    let movies = page
                        .index
                        .gfx_movies
                        .iter()
                        .filter_map(|file| Some((file.clone(), page.read(file)?)))
                        .collect();
                    crate::gfx::arrived(&page.resource, movies);
                    if page.index.has_pages() && crate::pages::host::start() {
                        tracing::info!(
                            "page of {}: {} files ready",
                            page.resource,
                            page.index.files.len()
                        );
                        crate::pages::host::page(&page);
                    }
                }
                Fetched::NoPage(resource) => {
                    crate::gfx::gone(&resource);
                    crate::gfx::arrived(&resource, Vec::new());
                    if crate::pages::host::pages().contains_key(&resource) {
                        crate::pages::host::unload(&resource);
                    }
                }
                // The resource stopped or its page changed under the download: the next
                // listing asks again.
                Fetched::Again(resource) => {
                    self.seen.remove(&resource);
                    self.listed = None;
                }
                // The last thing it brought: asked again, a thread that ended says so for ever.
                // Whether the connection is gone, the next synchronisation finds out.
                Fetched::Ended(error) => {
                    tracing::warn!("pages (NUI): the files stream ended ({error})");
                    self.restart();
                    return;
                }
            }
        }
    }

    /// What the pages and the natives the server ran have to say to the server.
    pub fn talk(&mut self, connection: &mut Connection) -> Result<(), Error> {
        self.talk_now(connection)?;
        push_function_answers(connection)?;
        push_native_answers(connection)?;
        push_guard_note(connection)
    }

    /// What the pages have to say to the server: their callbacks, and the pages the player
    /// took the focus back from. Called between the session's turns too, as soon as a callback
    /// waits, so a click does not wait for the next turn.
    pub fn talk_now(&mut self, connection: &mut Connection) -> Result<(), Error> {
        push_console(connection)?;
        push_callbacks(connection)?;
        push_released(connection)
    }
}

/// Every resource's page goes, and the phone's app that shows one.
fn unload_all() {
    crate::pages::phone_apps::clear();
    crate::pages::console::clear();
    for resource in crate::pages::host::pages().into_keys() {
        crate::pages::host::unload(&resource);
    }
}

/// The answer to a page whose callback the server refused for its rate (HTTP's "too many
/// requests").
const TOO_MANY: u16 = 429;
/// The answer to a page whose resource is not running (HTTP's "not found").
const NOT_RUNNING: u16 = 404;
/// The answer to a page whose callback could not be sent (HTTP's "service unavailable").
const LOST: u16 = 503;

/// The pages' callbacks, to the server (but those code in this game takes).
fn push_callbacks(connection: &mut Connection) -> Result<(), Error> {
    for callback in crate::pages::host::callbacks() {
        let ToServer::NuiCallback { id, .. } = &callback else {
            continue;
        };
        // One that code in this game took is answered here.
        if crate::ingame::mailbox::take_callback(&callback) {
            continue;
        }
        let id = *id;
        match connection.push(&callback) {
            Ok(()) => crate::pages::stats::pushed(id),
            Err(Error::Rate) => {
                crate::pages::host::fail(id, TOO_MANY, "too many callbacks at once")
            }
            Err(Error::Resource | Error::BadFrame) => {
                crate::pages::host::fail(id, NOT_RUNNING, "the resource is not running")
            }
            Err(error) => {
                crate::pages::host::fail(id, LOST, "the connection to the server was lost");
                return Err(error);
            }
        }
    }
    Ok(())
}

/// The pages the player took the keyboard and mouse back from (Escape held): their resources
/// hear it. A server that does not know the word, or a resource that stopped, has nobody to
/// tell.
fn push_released(connection: &mut Connection) -> Result<(), Error> {
    for resource in crate::pages::host::released() {
        match connection.push(&ToServer::NuiReleased { resource }) {
            Ok(()) | Err(Error::Rate | Error::Resource | Error::BadFrame) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// The sign-in to the server's console: never through the callbacks, which resources hear.
fn push_console(connection: &mut Connection) -> Result<(), Error> {
    for packet in crate::pages::console::said() {
        match connection.push(&packet) {
            Ok(()) | Err(Error::Rate | Error::Resource | Error::BadFrame) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// The anti-cheat's next words for its side on the server.
fn push_guard_note(connection: &mut Connection) -> Result<(), Error> {
    let Some(note) = crate::platform::guard::note() else {
        return Ok(());
    };
    match connection.push(&note) {
        Ok(()) | Err(Error::Rate | Error::Resource | Error::BadFrame) => Ok(()),
        Err(error) => Err(error),
    }
}

/// What in-game functions gave back.
fn push_function_answers(connection: &mut Connection) -> Result<(), Error> {
    let mut answers = crate::ingame::mailbox::answers();
    while !answers.is_empty() {
        match connection.push_all(&answers) {
            Ok(sent) => {
                let sent = sent.max(1);
                if crate::platform::settings::keys_log() {
                    log_reports(&answers[..sent.min(answers.len())], "sent");
                }
                answers.drain(..sent);
            }
            // An answer the server no longer waits for is nobody's loss.
            Err(error @ (Error::Rate | Error::Resource | Error::BadFrame)) => {
                if crate::platform::settings::keys_log() {
                    log_reports(&answers, &format!("refused by the server ({error})"));
                }
                break;
            }
            Err(error) => {
                crate::ingame::mailbox::unsent(answers);
                return Err(error);
            }
        }
    }
    Ok(())
}

/// What the natives the server ran gave back.
fn push_native_answers(connection: &mut Connection) -> Result<(), Error> {
    let mut answers = crate::natives::answers();
    while !answers.is_empty() {
        match connection.push_all(&answers) {
            Ok(sent) => {
                answers.drain(..sent.max(1));
            }
            // An answer the server no longer waits for is nobody's loss.
            Err(Error::Rate | Error::Resource | Error::BadFrame) => break,
            Err(error) => {
                crate::natives::unsent(answers);
                return Err(error);
            }
        }
    }
    Ok(())
}

/// A page to bring up to date: the resource, and the version of its page shown now.
struct Job {
    resource: String,
    shown: Option<String>,
}

/// What the files thread brought.
#[derive(Debug)]
enum Fetched {
    /// A page, all of its files on disk.
    Page(Page),
    /// The resource has no page (any more).
    NoPage(String),
    /// The resource stopped, or its page changed while it came.
    Again(String),
    /// The files stream ended, and why; the thread stopped.
    Ended(Error),
}

/// The files thread (`romevi-files`): it opens the files stream and downloads the pages it is
/// asked for, one after the other. Dropping it stops it after the piece it is fetching.
struct Fetcher {
    jobs: mpsc::Sender<Job>,
    fetched: mpsc::Receiver<Fetched>,
    stop: Arc<AtomicBool>,
}

impl Fetcher {
    /// Start the thread: `open` opens the files stream (on the thread), `cache` keeps the files.
    fn start<S: Duplex + Send + 'static>(
        open: impl FnOnce() -> Result<Files<S>, Error> + Send + 'static,
        cache: UiCache,
    ) -> std::io::Result<Self> {
        let (jobs, asked) = mpsc::channel();
        let (send, fetched) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("romevi-files".into())
            .spawn(move || {
                let mut files = match open() {
                    Ok(files) => files,
                    Err(error) => {
                        let _ = send.send(Fetched::Ended(error));
                        return;
                    }
                };
                while let Ok(job) = asked.recv() {
                    if stopped.load(Ordering::Relaxed) {
                        return;
                    }
                    let Some(fetched) = fetch(&mut files, &cache, job, &stopped) else {
                        continue;
                    };
                    let ended = matches!(fetched, Fetched::Ended(_));
                    if send.send(fetched).is_err() || ended {
                        return;
                    }
                }
            })?;
        Ok(Self {
            jobs,
            fetched,
            stop,
        })
    }

    /// Bring `resource`'s page up to date; `shown` is the version shown now.
    fn ask(&self, resource: &str, shown: Option<String>) {
        let _ = self.jobs.send(Job {
            resource: resource.to_owned(),
            shown,
        });
    }

    /// What the thread brought, if anything waits. Once it ended, its end, every time.
    fn take(&self) -> Option<Fetched> {
        match self.fetched.try_recv() {
            Ok(fetched) => Some(fetched),
            Err(mpsc::TryRecvError::Empty) => None,
            // The thread ended without saying why (it could not start its work).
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

/// One page brought up to date over `files`: none when nothing is to be done (the version
/// shown is the server's, the resource is not running, the cache refused it).
fn fetch<S: Duplex>(
    files: &mut Files<S>,
    cache: &UiCache,
    job: Job,
    stop: &AtomicBool,
) -> Option<Fetched> {
    let entry = match files.ui(&job.resource) {
        Ok(Some(entry)) => entry,
        Ok(None) => return Some(Fetched::NoPage(job.resource)),
        Err(Error::Resource) => return None,
        Err(error) => return Some(Fetched::Ended(error)),
    };
    if job.shown.as_deref() == Some(entry.hash.as_str()) {
        return None;
    }
    let mut download = match cache.begin(&job.resource, entry) {
        Ok(download) => download,
        Err(error) => {
            tracing::warn!("page of {}: {error}", job.resource);
            return None;
        }
    };
    loop {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        match cache.step(&mut download, files) {
            Ok(Some(page)) => return Some(Fetched::Page(page)),
            Ok(None) => {}
            Err(Error::Resource | Error::BadFrame) => return Some(Fetched::Again(job.resource)),
            Err(error) => return Some(Fetched::Ended(error)),
        }
    }
}

/// The characters of a report the keys log shows.
const REPORT_CHARS: usize = 64;

/// The keys log (`ROMEVI_KEYS_LOG=1`): the in-game functions' reports among `answers`, and what
/// became of them.
fn log_reports(answers: &[ToServer], what: &str) {
    for answer in answers {
        if let ToServer::Report { task, data } = answer {
            let whole = data.to_string();
            let mut data: String = whole.chars().take(REPORT_CHARS).collect();
            if data.len() < whole.len() {
                data.push('…');
            }
            tracing::info!("keys: report of run {task} {what}: {data}");
        }
    }
}

/// What the server pushed to this game: natives to run and in-game functions go to the game's
/// frame, the rest to the pages.
pub fn deliver(packets: Vec<ToClient>) {
    for packet in packets {
        match packet {
            ToClient::Native {
                id,
                name,
                args,
                resource,
            } => crate::natives::request(id, name, args, resource),
            ToClient::Sky(wish) => crate::platform::sky::wished(wish),
            ToClient::GuardAsk { data } => crate::platform::guard::asked(&data),
            packet @ (ToClient::Define { .. }
            | ToClient::Forget { .. }
            | ToClient::Run { .. }
            | ToClient::Send { .. }
            | ToClient::Cancel { .. }) => crate::ingame::mailbox::deliver(packet),
            packet => {
                if for_framework_page(&packet) {
                    tracing::debug!("the server's words for a framework page were dropped");
                    continue;
                }
                let Some(packet) = crate::pages::phone_apps::deliver(packet)
                    .and_then(crate::pages::console::deliver)
                    .and_then(crate::gameui::deliver)
                else {
                    continue;
                };
                if !crate::pages::host::deliver(packet) {
                    tracing::debug!("a packet this game does not handle was dropped");
                }
            }
        }
    }
}

/// Whether the server's `packet` is for one of the framework's own pages (the prompts): only
/// the framework speaks to those, so a server cannot show or answer one.
fn for_framework_page(packet: &ToClient) -> bool {
    match packet {
        ToClient::NuiMessage { resource, .. } | ToClient::NuiFocus { resource, .. } => {
            crate::pages::host::is_framework_page(resource)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_link::memory;
    use romevi_session::{VERSION, Wire, nui::UiIndex, resource::hash};

    /// A server's files stream in memory: `hud` has a page, `plain` none, `gone` is not running.
    /// It answers until the game's end goes.
    fn serve(theirs: memory::Pipe, index: Vec<u8>, blobs: BTreeMap<String, Vec<u8>>) {
        let mut wire = Wire::over(theirs).unwrap();
        assert_eq!(wire.read().unwrap(), format!("FILES {VERSION}"));
        wire.write("FILES").unwrap();
        while let Ok(frame) = wire.read_next() {
            let fields: Vec<&str> = frame.split_whitespace().collect();
            match fields.as_slice() {
                ["UI", "hud"] => wire
                    .write(&format!("UI {} {}", index.len(), hash(&index)))
                    .unwrap(),
                ["UI", "plain"] => wire.write("UI 0 -").unwrap(),
                ["UI", _] => wire.write("ERROR resource").unwrap(),
                ["BLOB", name, offset] => {
                    let offset: usize = offset.parse().unwrap();
                    let bytes = if *name == hash(&index) {
                        &index
                    } else {
                        &blobs[*name]
                    };
                    let end = bytes.len().min(offset + romevi_session::nui::BLOB_CHUNK);
                    wire.write_with_bytes(&format!("DATA {}", end - offset), &bytes[offset..end])
                        .unwrap();
                }
                other => panic!("{other:?}"),
            }
        }
    }

    fn next(fetcher: &Fetcher) -> Fetched {
        fetcher
            .fetched
            .recv_timeout(Duration::from_secs(10))
            .expect("the files thread brought nothing")
    }

    #[test]
    fn the_files_thread_downloads_pages_on_its_own_stream() {
        let home = std::env::temp_dir().join(format!("romevi-pages-{}", std::process::id()));
        let cache = UiCache::new(&home, "127.0.0.1:46060").unwrap();
        // A picture larger than one piece, and the page.
        let picture: Vec<u8> = (0..600_000u32).map(|i| (i % 251) as u8).collect();
        let page = b"<html>hud</html>".to_vec();
        let files: BTreeMap<String, Vec<u8>> = [
            ("ui/index.html".to_owned(), page.clone()),
            ("ui/logo.png".to_owned(), picture.clone()),
        ]
        .into();
        let index = UiIndex::build("ui/index.html", &files).unwrap();
        let blobs = files
            .values()
            .map(|bytes| (hash(bytes), bytes.clone()))
            .collect();
        let index = index.encode().unwrap();
        let (ours, theirs) = memory::pipe();
        let closer = ours.closer();
        let side = std::thread::spawn(move || serve(theirs, index, blobs));
        let fetcher = Fetcher::start(move || Files::over(Wire::over(ours)?), cache).unwrap();

        fetcher.ask("hud", None);
        let Fetched::Page(shown) = next(&fetcher) else {
            panic!("no page");
        };
        assert_eq!(shown.resource, "hud");
        assert_eq!(shown.read("ui/logo.png").unwrap(), picture);
        assert_eq!(shown.read("ui/index.html").unwrap(), page);
        // The version shown is the server's: nothing to do. A resource that stopped: nothing
        // either. One without a page says so. (They are answered in order.)
        fetcher.ask("hud", Some(shown.version.clone()));
        fetcher.ask("gone", None);
        fetcher.ask("plain", None);
        assert!(matches!(next(&fetcher), Fetched::NoPage(resource) if resource == "plain"));
        // Already on disk: the page comes again without its files.
        fetcher.ask("hud", None);
        assert!(matches!(next(&fetcher), Fetched::Page(again) if again.version == shown.version));
        // The stream ends: the thread says so and stops.
        closer();
        fetcher.ask("hud", Some("0".repeat(64)));
        assert!(matches!(next(&fetcher), Fetched::Ended(_)));
        side.join().unwrap();
        let _ = std::fs::remove_dir_all(&home);
    }

    /// The session's turn once hung here for ever: a slow server ended the files stream, and the
    /// thread's end was taken again and again.
    #[test]
    fn a_files_thread_that_ended_is_taken_once_and_let_go() {
        let (send, fetched) = mpsc::channel();
        send.send(Fetched::Ended(Error::Io(
            std::io::ErrorKind::TimedOut.into(),
        )))
        .unwrap();
        drop(send);
        let mut pages = Pages::new(None, "127.0.0.1:46060");
        pages.files = Some(Fetcher {
            jobs: mpsc::channel().0,
            fetched,
            stop: Arc::default(),
        });
        pages.collect();
        assert!(pages.files.is_none());
        pages.collect();
    }

    #[test]
    fn a_files_stream_that_cannot_open_ends_the_thread() {
        let home = std::env::temp_dir().join(format!("romevi-pages-off-{}", std::process::id()));
        let cache = UiCache::new(&home, "127.0.0.1:46060").unwrap();
        let (ours, theirs) = memory::pipe();
        let side = std::thread::spawn(move || {
            let mut wire = Wire::over(theirs).unwrap();
            wire.read().unwrap();
            wire.write("ERROR key").unwrap();
        });
        let fetcher = Fetcher::start(move || Files::over(Wire::over(ours)?), cache).unwrap();
        assert!(matches!(next(&fetcher), Fetched::Ended(Error::Key)));
        side.join().unwrap();
        let _ = std::fs::remove_dir_all(&home);
    }
}
