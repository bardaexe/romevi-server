// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's streamed assets in this game: the session thread keeps the assets thread
//! ([`fetch`]) going and tells the server where this game is (`assets.state`); the game's main
//! thread gives placed files to the game ([`tick`], through `romevi_game::stream`), and streamed
//! textures to its texture stores ([`textures`]); the model requests ask [`waiting`] first, so a
//! streamed model is not asked of the game before its files are live; [`consent`] asks first.

pub(crate) mod consent;
mod fetch;
mod give;
mod orders;
mod place;
mod shared;
mod textures;
mod trial;

pub use give::{tick, waiting};
pub use orders::orders;
pub(crate) use shared::gave_anything;

use fetch::{Consent, Fetched, Fetcher, Work};
use romevi_link::{Connection, asset_cache::AssetCache};
use romevi_session::assets::state::Report;
use romevi_session::{Error, packet::ToServer};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The player's choice for streamed assets (`never` refuses them).
const CONSENT: &str = "ROMEVI_ASSETS";
/// The word of [`CONSENT`] that refuses them.
const NEVER: &str = "never";
/// How long after the asset files stream ended it is opened again.
const OPEN_AGAIN: Duration = Duration::from_secs(5);
/// The least time between two reports that keep the same state.
const REPORT_EVERY: Duration = Duration::from_secs(1);

/// The session thread's side.
pub struct Assets {
    home: Option<PathBuf>,
    fetcher: Option<Fetcher>,
    started: Option<Instant>,
    /// The last report sent, and when.
    sent: Option<(Report, Instant)>,
    /// Said once: why there are no assets in this game.
    off: bool,
    /// Where files are placed: textures are built beside them.
    mount: Option<place::Mount>,
}

impl Assets {
    /// `home` is the ROME VI folder (none: no assets).
    pub fn new(home: Option<PathBuf>) -> Self {
        consent::begin();
        Self {
            home,
            fetcher: None,
            started: None,
            sent: None,
            off: false,
            mount: None,
        }
    }

    /// The connection was taken back: the stream is the old connection's, and the server hears
    /// this game's state again.
    pub fn reconnected(&mut self) {
        self.fetcher = None;
        self.started = None;
        self.sent = None;
    }

    /// One turn, after a synchronisation. Errors are the connection's.
    pub fn turn(&mut self, connection: &mut Connection) -> Result<(), Error> {
        self.collect();
        if self.fetcher.is_none() && self.started.is_none_or(|at| at.elapsed() >= OPEN_AGAIN) {
            self.started = Some(Instant::now());
            self.start(connection);
        }
        self.report(connection)
    }

    fn start(&mut self, connection: &Connection) {
        let Some(home) = &self.home else {
            return;
        };
        let work = AssetCache::new(home)
            .map_err(|error| error.to_string())
            .and_then(|cache| {
                let dir = crate::platform::settings::path(place::ASSETS_DIR);
                let mount = place::Mount::new(home, dir, place::drive())?;
                let consent = match crate::platform::settings::text(CONSENT) {
                    Some(word) if word.eq_ignore_ascii_case(NEVER) => Consent::Declined,
                    _ => Consent::Allowed,
                };
                Ok(Work {
                    cache,
                    mount,
                    consent,
                })
            });
        let work = match work {
            Ok(work) => work,
            Err(why) => {
                if !std::mem::replace(&mut self.off, true) {
                    tracing::warn!("assets: none in this game: {why}");
                }
                return;
            }
        };
        self.mount = Some(work.mount.clone());
        let link = connection.files_link();
        match Fetcher::start(move || link.open_assets(), work) {
            Ok(fetcher) => self.fetcher = Some(fetcher),
            Err(error) => tracing::warn!("assets: the assets thread: {error}"),
        }
    }

    /// What the assets thread brought since the last turn.
    fn collect(&mut self) {
        let Some(fetcher) = &self.fetcher else {
            return;
        };
        while let Some(fetched) = fetcher.take() {
            let mut guard = shared::lock();
            let Some(shared) = guard.as_mut() else {
                return;
            };
            match fetched {
                Fetched::Listed(files, total) => shared.listed(&files, total),
                Fetched::Progress(bytes, total) => shared.downloading = Some((bytes, total)),
                Fetched::Placed(placed) => {
                    shared.downloading = None;
                    // Streamed textures go to the game's texture stores, not its streamer.
                    let (streamed, mut given) = textures::split(placed);
                    // Archetypes last: their models' files are registered before them.
                    given.sort_by_key(|placed| {
                        placed.kind == romevi_session::assets::Kind::Archetypes
                    });
                    shared.pending.extend(given);
                    if let Some(mount) = &self.mount {
                        drop(guard);
                        textures::placed(mount, &streamed);
                        continue;
                    }
                }
                Fetched::Failed(failure) => {
                    shared.downloading = None;
                    shared.failure = Some(failure);
                    tracing::warn!("assets: refused here ({})", failure.word());
                }
                // The last thing it brought: asked again, a thread that ended says so for ever.
                Fetched::Ended(error) => {
                    tracing::info!("assets: the asset files stream ended ({error})");
                    self.fetcher = None;
                    return;
                }
            }
        }
    }

    /// Tell the server where this game is, when that changed (at most once a second while it
    /// keeps its state).
    fn report(&mut self, connection: &mut Connection) -> Result<(), Error> {
        let report = shared::lock()
            .as_ref()
            .map(shared::Shared::report)
            .unwrap_or_default();
        let due = match &self.sent {
            None => true,
            Some((sent, at)) => {
                *sent != report && (sent.state != report.state || at.elapsed() >= REPORT_EVERY)
            }
        };
        if !due || (self.sent.is_none() && report.state == Default::default()) {
            return Ok(());
        }
        match connection.push(&ToServer::AssetsState(report)) {
            Ok(()) => {}
            // An older server does not know the packet: nothing to tell it.
            Err(Error::BadFrame | Error::Rate | Error::Resource) => {}
            Err(error) => return Err(error),
        }
        self.sent = Some((report, Instant::now()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The session's turn once hung here for ever, as with the pages' files thread.
    #[test]
    fn an_assets_thread_that_ended_is_taken_once_and_let_go() {
        let mut assets = Assets::new(None);
        assets.fetcher = Some(Fetcher::ended(Error::Io(
            std::io::ErrorKind::TimedOut.into(),
        )));
        assets.collect();
        assert!(assets.fetcher.is_none());
        assets.collect();
    }

    #[test]
    fn a_server_that_came_back_hears_the_state_again() {
        let mut assets = Assets::new(None);
        assets.sent = Some((Report::default(), Instant::now()));
        assets.reconnected();
        assert!(assets.sent.is_none());
    }
}
