// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The session thread: the launcher's sign-in and presence, joining the server, and getting back on
//! when the connection drops.

use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use romevi_link::Connection;
use romevi_link::quic::{Fingerprint, Trust};

use crate::net::reconnect::{self, Next, Way, Window};
use crate::platform::launcher::{self, Link};
use crate::platform::session::{Session, Status};
use crate::platform::settings;

use super::seat::{Entry, Seat};

/// How often the game tells the launcher it is still running.
const PING_EVERY: Duration = Duration::from_secs(2);

/// What a player sees when the launcher gave no key for a server on another PC.
pub(super) const UPDATE_LAUNCHER: &str = "Update the ROME VI launcher to join this server.";

/// Whom the game trusts as the server at `address`: the key the launcher was given for it (the
/// portal vouches for it). Without one, only a server on this PC: the game never connects to
/// another without a pin.
pub(super) fn trust(address: SocketAddr, key: Option<&str>) -> Result<Trust, String> {
    match key {
        Some(key) => key
            .parse::<Fingerprint>()
            .map(Trust::Key)
            .map_err(|_| UPDATE_LAUNCHER.to_string()),
        None if address.ip().to_canonical().is_loopback() => Ok(Trust::Loopback),
        None => Err(UPDATE_LAUNCHER.to_string()),
    }
}

/// What a player sees when the server could not be reached.
fn unreachable(address: SocketAddr, error: &std::io::Error) -> String {
    format!(
        "Could not reach the server at {address} ({error}). It may be off, or its UDP port is not open to the internet. Some networks block UDP."
    )
}

impl Session {
    /// Start connecting to the server the launcher chose (`ROMEVI_SERVER`).
    pub fn start() -> Session {
        let session = Session::default();
        session.set_status(Status::Connecting);
        let worker = session.clone();
        let spawned = std::thread::Builder::new()
            .name("romevi-session".into())
            .spawn(move || {
                let reason = match worker.run() {
                    Ok(()) => "You left the server.".to_string(),
                    Err(reason) => reason,
                };
                tracing::info!("offline: {reason}");
                worker.set_status(Status::Offline(reason));
                worker.set_ended();
            });
        if spawned.is_err() {
            session.set_status(Status::Offline("The session could not start.".into()));
            session.set_ended();
        }
        session
    }

    pub(super) fn run(&self) -> Result<(), String> {
        let link = Link::from_env().map_err(|_| launcher::REQUIRED.to_string())?;
        let server = crate::platform::target::server()
            .ok_or_else(|| "No server was chosen in the launcher.".to_string())?;
        let address = resolve(&server)
            .ok_or_else(|| format!("The server address {server} could not be found."))?;

        let launcher_lost = self.keep_launcher(&link)?;

        // Requests to the launcher are numbered, and the numbers only go up for the game run.
        let counter = launcher::counter();
        let mut seat = Seat {
            link: link.clone(),
            counter: counter.clone(),
            server: server.clone(),
            address,
            lease: None,
        };
        let joined = seat.ask().map_err(|error| match error {
            launcher::Error::Refused(reason) | launcher::Error::Portal(reason)
                if !reason.is_empty() =>
            {
                reason
            }
            _ => launcher::REQUIRED.to_string(),
        })?;
        if let Some(path) = romevi_link::quic::keylog::path() {
            tracing::warn!("{}", romevi_link::quic::keylog::warning(&path));
        }
        let mut connection = seat.enter(joined).map_err(|error| match error {
            Entry::Final(message) => message,
            Entry::Session(romevi_session::Error::Io(error)) => unreachable(address, &error),
            Entry::Session(error @ romevi_session::Error::Identity) => error.to_string(),
            Entry::Session(error) => format!("The server refused to let you in: {error}."),
        })?;
        tracing::info!("joined {server} as player {}", connection.player_id);
        crate::voice::seated(connection.voice_lane());
        self.set_status(Status::Online {
            player: connection.player_id.get(),
        });

        // Telemetry, straight to the portal, while the server and the player allow it.
        let telemetry = crate::net::telemetry::start(link.clone(), counter.clone());
        // Voice, as the player set it in the launcher and while the server hands it on.
        let voice = crate::voice::start(link.clone(), counter.clone());
        // A server's profile prompts, shown here as the launcher shows them.
        let prompts = crate::pages::profile_prompt::start(link.clone(), counter.clone());
        let mut pages =
            crate::pages::files::Pages::new(settings::home().as_deref(), &address.to_string());
        crate::platform::log::register_logger();
        let result = self.play(&mut connection, &mut seat, &launcher_lost, &mut pages);
        crate::pages::notice::hide();
        pages.close();
        self.stop.store(true, Ordering::Relaxed);
        telemetry.finish();
        prompts.finish();
        crate::voice::left();
        voice.finish();
        let lease = seat.lease.take();
        seat.give_back(lease);
        result
    }

    /// The launcher has to stay with the game: lose it, and the game goes offline. Its presence
    /// is pinged every [`PING_EVERY`] on a thread of its own, for the whole game run (a switch
    /// to another server keeps it: the launcher takes a closed presence for a game that is
    /// gone); what it gives says the launcher was lost.
    fn keep_launcher(&self, link: &Link) -> Result<Arc<AtomicBool>, String> {
        static PRESENCE: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
        let mut kept = PRESENCE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(lost) = kept.as_ref() {
            return Ok(lost.clone());
        }
        let mut presence = link
            .presence()
            .map_err(|_| launcher::REQUIRED.to_string())?;
        presence
            .ping(None)
            .map_err(|_| launcher::REQUIRED.to_string())?;
        let launcher_lost = Arc::new(AtomicBool::new(false));
        {
            let lost = launcher_lost.clone();
            std::thread::Builder::new()
                .name("romevi-launcher".into())
                .spawn(move || {
                    loop {
                        std::thread::sleep(PING_EVERY);
                        if presence.ping(None).is_err() {
                            lost.store(true, Ordering::Relaxed);
                            return;
                        }
                    }
                })
                .map_err(|_| "The session could not start.".to_string())?;
        }
        *kept = Some(launcher_lost.clone());
        Ok(launcher_lost)
    }

    /// The connection to the server dropped: get back on within [`reconnect::WINDOW`], with the
    /// notice over the game counting down, or give up and say why.
    pub(super) fn reconnect(
        &self,
        connection: &mut Connection,
        seat: &mut Seat,
        launcher_lost: &AtomicBool,
    ) -> Result<(), String> {
        let window = Window::new(Instant::now());
        crate::pages::notice::show(window.deadline());
        let result = self.get_back(connection, seat, launcher_lost, window);
        crate::pages::notice::hide();
        result
    }

    fn get_back(
        &self,
        connection: &mut Connection,
        seat: &mut Seat,
        launcher_lost: &AtomicBool,
        window: Window,
    ) -> Result<(), String> {
        let mut way = Way::Resume;
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            if launcher_lost.load(Ordering::Relaxed) {
                return Err(launcher::REQUIRED.to_string());
            }
            let Some(left) = window.left(Instant::now()) else {
                tracing::warn!(
                    "not back on the server within {} s",
                    reconnect::WINDOW.as_secs()
                );
                return Err(reconnect::LOST.to_string());
            };
            std::thread::sleep(reconnect::RETRY_EVERY.min(left));
            let tried = match way {
                Way::Resume => connection.resume(),
                Way::Join => match seat.join_again() {
                    Ok(joined) => {
                        *connection = joined;
                        Ok(())
                    }
                    // No key to trust the server by, or the portal cannot be reached: trying
                    // again would not help.
                    Err(Entry::Final(message)) => return Err(message),
                    Err(Entry::Session(error)) => Err(error),
                },
            };
            let error = match tried {
                Ok(()) => {
                    match way {
                        Way::Resume => tracing::info!("took the seat back"),
                        Way::Join => tracing::info!(
                            "joined again as player {} (the seat was gone)",
                            connection.player_id
                        ),
                    }
                    return Ok(());
                }
                Err(error) => error,
            };
            match reconnect::after(way, &error) {
                Next::End(reason) => return Err(reason),
                Next::Again(next) => {
                    if next != way {
                        tracing::info!(
                            "the server no longer has the seat ({error}); joining again"
                        );
                    } else {
                        tracing::debug!("not back on the server yet: {error}");
                    }
                    way = next;
                }
            }
        }
    }
}

/// The server as `host:port`, as the launcher passes it.
pub(super) fn resolve(server: &str) -> Option<SocketAddr> {
    let (_, port) = server.rsplit_once(':')?;
    port.parse::<u16>().ok().filter(|&port| port != 0)?;
    server.to_socket_addrs().ok()?.next()
}
