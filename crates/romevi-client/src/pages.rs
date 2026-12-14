//! Keeping the pages (NUI) of the server's resources up to date, on the session thread: which
//! resources have a page, downloading what is missing a piece at a time between two
//! synchronisations, and carrying what the server and the pages say to each other. The
//! server's packets all come this way (pushed, [`deliver`]), so the natives it runs here and
//! their answers do too.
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
        crate::ingame::reconnected();
        self.listed = None;
        self.downloading = None;
    }

    /// The game left: no page stays.
    pub fn close(&mut self) {
        crate::natives::clear();
        crate::ingame::reconnected();
        for resource in crate::nui::pages().into_keys() {
            crate::nui::unload(&resource);
        }
    }

    /// One turn, after a synchronisation. Errors are the connection's.
    pub fn turn(&mut self, connection: &mut Connection) -> Result<(), Error> {
        let started = Instant::now();
        self.talk(connection)?;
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
                // The framework's own page's name is not a resource's to take.
                if self.seen.get(name) != Some(version)
                    && !self.asking.contains(name)
                    && name != crate::profile_prompt::RESOURCE
                {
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
                            tracing::info!(
                                "page of {}: {} files ready",
                                page.resource,
                                page.index.files.len()
                            );
                            crate::nui::page(&page);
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

    /// What the pages and the natives the server ran have to say to the server.
    pub fn talk(&mut self, connection: &mut Connection) -> Result<(), Error> {
        for callback in crate::nui::callbacks() {
            let ToServer::NuiCallback { id, .. } = &callback else {
                continue;
            };
            // One that code in this game took is answered here, as is the profile prompt's.
            if crate::profile_prompt::take_callback(&callback)
                || crate::ingame::take_callback(&callback)
            {
                continue;
            }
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
        // The pages the player took the keyboard and mouse back from (Escape held): their
        // resources hear it. A server that does not know the word, or a resource that stopped,
        // has nobody to tell.
        for resource in crate::nui::released() {
            match connection.push(&ToServer::NuiReleased { resource }) {
                Ok(()) | Err(Error::Rate | Error::Resource | Error::BadFrame) => {}
                Err(error) => return Err(error),
            }
        }
        // What in-game functions gave back.
        let mut answers = crate::ingame::answers();
        while !answers.is_empty() {
            match connection.push_all(&answers) {
                Ok(sent) => {
                    let sent = sent.max(1);
                    if crate::ingame::keys_log() {
                        log_reports(&answers[..sent.min(answers.len())], "sent");
                    }
                    answers.drain(..sent);
                }
                // An answer the server no longer waits for is nobody's loss.
                Err(error @ (Error::Rate | Error::Resource | Error::BadFrame)) => {
                    if crate::ingame::keys_log() {
                        log_reports(&answers, &format!("refused by the server ({error})"));
                    }
                    break;
                }
                Err(error) => {
                    crate::ingame::unsent(answers);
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

/// The keys log (`ROMEVI_KEYS_LOG=1`): the in-game functions' reports among `answers`, and what
/// became of them.
fn log_reports(answers: &[ToServer], what: &str) {
    for answer in answers {
        if let ToServer::Report { task, data } = answer {
            let whole = data.to_string();
            let mut data: String = whole.chars().take(64).collect();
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
            packet @ (ToClient::Define { .. }
            | ToClient::Forget { .. }
            | ToClient::Run { .. }
            | ToClient::Send { .. }
            | ToClient::Cancel { .. }) => crate::ingame::deliver(packet),
            packet => {
                if !crate::nui::deliver(packet) {
                    tracing::debug!("a packet this game does not handle was dropped");
                }
            }
        }
    }
}
