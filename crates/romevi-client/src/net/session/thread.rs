// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The session thread: the launcher's sign-in and presence, joining the server, and getting back on
//! when the connection drops.

use std::net::{SocketAddr, ToSocketAddrs};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use romevi_link::quic::{Fingerprint, Trust};
use romevi_link::{Connection, Goodbye};

use crate::net::reconnect::{self, Next, Way, Window};
use crate::platform::launcher::{self, Link};
use crate::platform::session::{Session, Status};
use crate::platform::settings;

use super::portal::{ANSWER_WAIT, Portal};
use super::seat::{Entry, Seat, first_answer};

/// A whole, in percent.
const PERCENT: f32 = 100.0;

/// How often the game tells the launcher it is still running.
const PING_EVERY: Duration = Duration::from_secs(2);

/// How often the player's answer is looked for once the time to get back is over.
const ANSWER_LOOK: Duration = Duration::from_millis(100);

/// What a player sees when the launcher gave no key for a server on another PC.
pub(super) const UPDATE_LAUNCHER: &str = "Update the ROME VI launcher to join this server.";

/// What a player sees when the launcher does not say what they allow a server.
pub(crate) const UPDATE_TO_PLAY: &str = "Update the ROME VI launcher to play on servers.";

/// What a player sees when the session thread failed.
pub(super) const FAILED: &str = "ROME VI's connection to the server failed.";

/// What a panic said.
fn words_of(failure: &(dyn std::any::Any + Send)) -> &str {
    failure
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| failure.downcast_ref::<&str>().copied())
        .unwrap_or("it did not say why")
}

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

/// Why the first join failed, for the player.
fn not_entered(address: SocketAddr, entry: Entry) -> String {
    match entry {
        Entry::Final(message) => message,
        Entry::Kept(why) => reconnect::over(Some(why)).to_string(),
        Entry::Session(romevi_session::Error::Io(error)) => unreachable(address, &error),
        Entry::Session(
            error @ (romevi_session::Error::Identity
            | romevi_session::Error::Refused(_)
            | romevi_session::Error::Kicked(_)),
        ) => error.to_string(),
        Entry::Session(error) => format!("The server refused to let you in: {error}."),
    }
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
                worker.over(catch_unwind(AssertUnwindSafe(|| worker.run())));
            });
        if spawned.is_err() {
            session.set_status(Status::Offline("The session could not start.".into()));
            session.set_ended();
        }
        session
    }

    /// The thread's last step, whatever `outcome` it came to, a failure of our own code too: the
    /// session is offline and says why, so nobody goes on waiting for it.
    pub(super) fn over(&self, outcome: std::thread::Result<Result<(), String>>) {
        let reason = match outcome {
            Ok(Ok(())) => "You left the server.".to_string(),
            Ok(Err(reason)) => reason,
            Err(failure) => {
                tracing::error!("the session thread failed: {}", words_of(failure.as_ref()));
                self.state.clear_poison();
                self.set_in_world(false);
                FAILED.to_string()
            }
        };
        tracing::info!("offline: {reason}");
        self.watch.over();
        self.set_status(Status::Offline(reason));
        self.set_ended();
    }

    pub(super) fn run(&self) -> Result<(), String> {
        let link = Link::of_game().map_err(|_| launcher::REQUIRED.to_string())?;
        let server = crate::platform::target::server()
            .ok_or_else(|| "No server was chosen in the launcher.".to_string())?;
        let address = resolve(&server)
            .ok_or_else(|| format!("The server address {server} could not be found."))?;

        let launcher_lost = self.keep_launcher(&link)?;

        // Requests to the launcher are numbered, and the numbers only go up for the game run.
        let counter = launcher::counter();
        super::other_runtime::only_mod(&link, &counter)?;
        if !crate::pages::permissions::are_told(&link, &counter) {
            return Err(UPDATE_TO_PLAY.to_string());
        }
        let mut seat = Seat {
            link: link.clone(),
            counter: counter.clone(),
            server: server.clone(),
            address,
            lease: None,
        };
        let window = Window::new(Instant::now());
        let joined = first_answer(
            window,
            || seat.ask(),
            |time| self.wait_on(time, &launcher_lost),
        );
        if joined.is_err() {
            crate::pages::notice::hide_hold();
        }
        let joined = joined?;
        if let Some(path) = romevi_link::quic::keylog::path() {
            tracing::warn!("{}", romevi_link::quic::keylog::warning(&path));
        }
        let entered = seat.enter(joined, &mut |held| self.held(held));
        crate::pages::notice::hide_hold();
        let mut connection = entered.map_err(|entry| not_entered(address, entry))?;
        tracing::info!("joined {server} as player {}", connection.player_id);
        self.watch.heard(Instant::now());
        self.seated(&mut connection);

        // Telemetry, straight to the portal, while the server and the player allow it.
        let telemetry = crate::net::telemetry::start(link.clone(), counter.clone());
        // Voice, as the player set it in the launcher and while the server hands it on.
        let voice = crate::voice::start(link.clone(), counter.clone());
        // What the player allows this server, as the launcher asked them before the join.
        let permissions = crate::pages::permissions::start(link.clone(), counter.clone());
        let mut pages =
            crate::pages::files::Pages::new(settings::home().as_deref(), &address.to_string());
        crate::platform::log::register_logger();
        let result = self.play(&mut connection, &mut seat, &launcher_lost, &mut pages);
        // The seat is free at once, not kept for a game that does not come back.
        let launcher_lost = launcher_lost.load(Ordering::Relaxed);
        connection.say_goodbye(goodbye(&result, self.goes_on(), launcher_lost));
        // What follows waits for the launcher, not for the server: off it already.
        self.watch.over();
        self.set_status(Status::Connecting);
        pages.close();
        self.stop.store(true, Ordering::Relaxed);
        telemetry.finish();
        permissions.finish();
        crate::capture::clear();
        crate::voice::left();
        voice.finish();
        let lease = seat.lease.take();
        seat.give_back(lease);
        result
    }

    /// On the server, after a join, a switch or a lost connection alike: the server may be a new
    /// one that knows nothing of this game, so it hears again what is said once.
    pub(super) fn seated(&self, connection: &mut Connection) {
        super::other_runtime::tell(connection);
        crate::voice::seated(connection.voice_lane());
        self.entered.store(true, Ordering::Release);
        self.set_status(Status::Online {
            player: connection.player_id.get(),
        });
    }

    /// The server is silent before the first join: the player is told that the game is still
    /// connecting, and `time` passes. False once there is nothing to wait for.
    fn wait_on(&self, time: Duration, launcher_lost: &AtomicBool) -> bool {
        crate::pages::notice::show_hold("", None);
        std::thread::sleep(time);
        !self.stop.load(Ordering::Relaxed) && !launcher_lost.load(Ordering::Relaxed)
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

    /// A resource of the server holds the join: the player is told what it says (the notice
    /// over the game, drawn over the loading screen too), and the status says so.
    pub(super) fn held(&self, held: &romevi_session::Held) {
        let percent = held
            .progress
            .map(|progress| (progress.clamp(0.0, 1.0) * PERCENT).round() as u8);
        let status = Status::Held {
            message: held.message.clone(),
            progress: percent,
        };
        if self.status() != status {
            tracing::info!(
                "join: held by the server ({})",
                if held.message.is_empty() {
                    "no message"
                } else {
                    &held.message
                }
            );
        }
        crate::pages::notice::show_hold(&held.message, percent);
        self.set_status(status);
    }

    /// The connection to the server dropped: get back on within [`reconnect::WINDOW`] (counted
    /// from when the frame noticed the silence, if it did first), and again for as long as the player
    /// wants it tried, or give up and say why. The frame shows how it goes
    /// (`crate::frame::away`).
    pub(super) fn reconnect(
        &self,
        connection: &mut Connection,
        seat: &mut Seat,
        launcher_lost: &AtomicBool,
    ) -> Result<(), String> {
        let window = Window::new(self.watch.returning(Instant::now()));
        let result = self.get_back(connection, seat, launcher_lost, window);
        match &result {
            Ok(()) => self.watch.back(Instant::now()),
            Err(_) => self.watch.over(),
        }
        result
    }

    fn get_back(
        &self,
        connection: &mut Connection,
        seat: &mut Seat,
        launcher_lost: &AtomicBool,
        mut window: Window,
    ) -> Result<(), String> {
        let mut way = Way::Resume;
        let mut portal = Portal::default();
        let mut kept = None;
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
                window = self.told_to_try_again(reconnect::over(kept), launcher_lost)?;
                continue;
            };
            std::thread::sleep(reconnect::RETRY_EVERY.min(left));
            let tried = self.come_back(way, connection, seat, &mut window, &mut portal);
            let error = match tried {
                Ok(()) => return Ok(()),
                // No key to trust the server by: trying again would not help.
                Err(Entry::Final(message)) => return Err(message),
                Err(Entry::Kept(why)) => {
                    if kept.replace(why) != Some(why) {
                        tracing::warn!(
                            "not coming back on the server for now: {}",
                            reconnect::over(kept)
                        );
                    }
                    continue;
                }
                Err(Entry::Session(error)) => error,
            };
            kept = None;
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

impl Session {
    /// The time to get back is over, for `reason`: wait until the player wants it tried again (a new
    /// window), or leaves (nothing is tried any more then).
    fn told_to_try_again(
        &self,
        reason: &str,
        launcher_lost: &AtomicBool,
    ) -> Result<Window, String> {
        self.watch.gave_up(reason.to_owned());
        while self.watch.has_given_up() && !self.stop.load(Ordering::Relaxed) {
            if launcher_lost.load(Ordering::Relaxed) {
                return Err(launcher::REQUIRED.to_string());
            }
            std::thread::sleep(ANSWER_LOOK);
        }
        tracing::info!("the player wants to get back on the server: trying again");
        Ok(Window::new(Instant::now()))
    }

    /// One try to come back, `way`. The launcher is asked about the portal first: while it cannot
    /// be reached nothing is tried.
    fn come_back(
        &self,
        way: Way,
        connection: &mut Connection,
        seat: &mut Seat,
        window: &mut Window,
        portal: &mut Portal,
    ) -> Result<(), Entry> {
        let left = window.left(Instant::now()).unwrap_or_default();
        let ask = || super::portal::ask(&seat.link, &seat.counter);
        if let Some(why) = portal.keeps_away(ask, ANSWER_WAIT.min(left)) {
            return Err(Entry::Kept(why));
        }
        match way {
            Way::Resume => {
                connection.resume().map_err(Entry::Session)?;
                crate::world::came_back(true);
                tracing::info!("took the seat back");
            }
            Way::Join => {
                *connection = self.join_again(seat, window)?;
                crate::world::came_back(false);
                tracing::info!(
                    "joined again as player {} (the seat was gone)",
                    connection.player_id
                );
            }
        }
        Ok(())
    }

    /// Join again on the way back (the seat was gone). While the server holds the join, its
    /// words show and `window` does not count down: it is moved on by the time held.
    fn join_again(&self, seat: &mut Seat, window: &mut Window) -> Result<Connection, Entry> {
        let mut held_since = None;
        let joined = seat.join_again(&mut |held| {
            held_since.get_or_insert_with(Instant::now);
            self.held(held);
        });
        if let Some(since) = held_since {
            crate::pages::notice::hide_hold();
            self.set_status(Status::Connecting);
            let held = since.elapsed();
            *window = window.paused(held);
            self.watch.paused(held);
        }
        joined
    }
}

/// What the server is told as the session ends with `result`; `goes_on`: to another server.
pub(super) fn goodbye(result: &Result<(), String>, goes_on: bool, launcher_lost: bool) -> Goodbye {
    match result {
        _ if launcher_lost => Goodbye::LauncherGone,
        Ok(()) if goes_on => Goodbye::OtherServer,
        Ok(()) => Goodbye::Left,
        Err(_) => Goodbye::Failed,
    }
}

/// The server as `host:port`, as the launcher passes it.
pub(super) fn resolve(server: &str) -> Option<SocketAddr> {
    let (_, port) = server.rsplit_once(':')?;
    port.parse::<u16>().ok().filter(|&port| port != 0)?;
    server.to_socket_addrs().ok()?.next()
}
