//! Keeping the pages (NUI) of the server's resources up to date, on the session thread: which
//! resources have a page, downloading what is missing a piece at a time between two
//! synchronisations, and carrying what the server and the pages say to each other. The
//! server's packets all come this way, so the natives it runs here and their answers do too.
use romevi_session::{
    Connection, Error,
    packet::{ToClient, ToServer},
    resource::ui_cache::{Download, UiCache},
};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// How often the list of running resources is read again.
const LIST_EVERY: Duration = Duration::from_secs(5);
/// How long one turn may spend downloading before the game's motion is sent again.
const TURN: Duration = Duration::from_millis(30);

pub struct Pages {
    cache: Option<UiCache>,
    listed: Option<Instant>,
    /// Running resources by the version last looked at.
    seen: BTreeMap<String, String>,
    /// Resources whose page is to be asked for.
    asking: Vec<String>,
    downloading: Option<Download>,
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
            asking: Vec::new(),
            downloading: None,
        }
    }

    /// The connection was lost and taken back: the server starts over with this game.
    pub fn reconnected(&mut self) {
        crate::nui::release_focus();
        crate::natives::clear();
        self.listed = None;
        self.downloading = None;
    }

    /// The game left: no page stays.
    pub fn close(&mut self) {
        crate::natives::clear();
        for resource in crate::nui::pages().into_keys() {
            crate::nui::unload(&resource);
        }
    }

    /// One turn, after a synchronisation that said `packets` wait. Errors are the connection's.
    pub fn turn(&mut self, connection: &mut Connection, packets: usize) -> Result<(), Error> {
        let started = Instant::now();
        self.talk(connection, packets)?;
        let Some(cache) = &self.cache else {
            return Ok(());
        };
        if self.listed.is_none_or(|at| at.elapsed() >= LIST_EVERY) {
            self.listed = Some(Instant::now());
            let running: BTreeMap<String, String> = connection
                .resources()?
                .into_iter()
                .map(|info| (info.name, info.version_hash))
                .collect();
            for resource in crate::nui::pages().into_keys() {
                if !running.contains_key(&resource) {
                    crate::nui::unload(&resource);
                }
            }
            for (name, version) in &running {
                if self.seen.get(name) != Some(version) && !self.asking.contains(name) {
                    self.asking.push(name.clone());
                }
            }
            self.seen = running;
        }
        while started.elapsed() < TURN {
            if let Some(download) = &mut self.downloading {
                match cache.step(download, connection) {
                    Ok(Some(page)) => {
                        self.downloading = None;
                        if crate::nui::start() {
                            let index = serde_json::to_value(&page.index).unwrap_or_default();
                            tracing::info!(
                                "page of {}: {} files ready",
                                page.resource,
                                page.index.files.len()
                            );
                            crate::nui::page(&page.resource, &page.version, page.root(), &index);
                        }
                    }
                    Ok(None) => {}
                    // The resource stopped or its page changed under the download: the
                    // next listing asks again.
                    Err(Error::Resource | Error::BadFrame) => {
                        self.downloading = None;
                        self.listed = None;
                    }
                    Err(error) => return Err(error),
                }
                continue;
            }
            let Some(resource) = self.asking.pop() else {
                break;
            };
            match connection.ui(&resource) {
                Ok(Some(entry)) => {
                    if crate::nui::pages().get(&resource) == Some(&entry.hash) {
                        continue;
                    }
                    match cache.begin(&resource, entry) {
                        Ok(download) => self.downloading = Some(download),
                        Err(error) => tracing::warn!("page of {resource}: {error}"),
                    }
                }
                Ok(None) => {
                    if crate::nui::pages().contains_key(&resource) {
                        crate::nui::unload(&resource);
                    }
                }
                Err(Error::Resource) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// What the server says to the pages, and what they call it with.
    fn talk(&mut self, connection: &mut Connection, packets: usize) -> Result<(), Error> {
        // A page that waits for an answer is worth a question to the server even when the
        // last (possibly older) state did not announce packets.
        if packets > 0 || crate::nui::waiting() {
            // One PULL brings many; this is at most 8 questions to the server in a turn.
            for _ in 0..packets.clamp(1, 512) {
                match connection.pull()? {
                    Some(ToClient::Native { id, name, args }) => {
                        crate::natives::request(id, name, args);
                    }
                    Some(packet) => {
                        if !crate::nui::deliver(packet) {
                            tracing::debug!("a packet this game does not handle was dropped");
                        }
                    }
                    None => break,
                }
            }
        }
        for callback in crate::nui::callbacks() {
            let ToServer::NuiCallback { id, .. } = &callback else {
                continue;
            };
            let id = *id;
            match connection.push(&callback) {
                Ok(()) => {}
                Err(Error::Rate) => crate::nui::fail(id, 429, "too many callbacks at once"),
                Err(Error::Resource | Error::BadFrame) => {
                    crate::nui::fail(id, 404, "the resource is not running")
                }
                Err(error) => {
                    crate::nui::fail(id, 503, "the connection to the server was lost");
                    return Err(error);
                }
            }
        }
        // What the natives the server ran gave back.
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
}
