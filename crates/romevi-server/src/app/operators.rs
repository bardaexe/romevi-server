// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who may use the server's console from elsewhere than its window by the RCON password: the
//! password and the wrong ones counted, the file of who did what, and the players who signed in
//! from the game.
//!
//! A player signs in like this: they write `/rcon` in the chat, the server's own code has their
//! game open a field of the framework's own (`console.ask`, with a token for that one opening),
//! and what they type there comes back to [`Hub::console_sign_in`] and goes no further. No
//! resource, log line, event or anti-cheat message ever holds it.
use crate::{
    app::{Hub, Requester},
    config::{Setting, Takes, Value, place},
    identity::{
        attempts::{Attempts, Source, Verdict},
        rcon_password::{self, RconPassword},
        token,
    },
    store::audit::AuditFile,
    world::decisions::Outgoing,
};
use romevi_session::{
    PlayerId,
    console::{ASK_SECONDS, SignIn, Typed},
    packet::ToClient,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    time::{Duration, Instant},
};

/// Whether players may sign in to the console from the game (`set rcon_players off`).
const PLAYERS: &str = "rcon_players";

/// Where tools connect (`rcon`), and where they do when nothing is set: this PC alone.
pub(crate) const LISTEN: &str = "rcon_listen";
pub(crate) const DEFAULT_LISTEN: &str = "127.0.0.1:46061";

/// The settings of the console's use from elsewhere: the password, from secrets.toml, where tools
/// connect, and whether players may sign in.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::start(
        "rcon_password",
        place("rcon", "password"),
        Takes::Text,
        Value::Unset,
        module_path!(),
    )
    .secret(),
    Setting::start(
        LISTEN,
        place("rcon", "listen"),
        Takes::Text,
        Value::Text(DEFAULT_LISTEN),
        module_path!(),
    ),
    Setting::live(
        PLAYERS,
        place("rcon", "players"),
        Takes::Switch,
        Value::Switch(true),
        module_path!(),
    ),
];

/// How long a sign-in lasts at most, over RCON and in the game.
pub(crate) const SIGNED_IN_FOR: Duration = Duration::from_secs(12 * 60 * 60);

/// Closes the server, given why.
type Quit = Arc<dyn Fn(&str) + Send + Sync>;

/// What the threads share of the console's use from elsewhere.
#[derive(Default)]
pub(crate) struct Operators {
    /// The RCON password; none while the owner set none, and nobody signs in.
    pub(crate) password: OnceLock<Arc<RconPassword>>,
    /// Closes the server, once its console runs.
    pub(crate) quit: OnceLock<Quit>,
    audit: OnceLock<AuditFile>,
    attempts: Mutex<Attempts>,
    desk: Mutex<Desk>,
}

/// The players' sign-ins, each held to one connection.
#[derive(Default)]
struct Desk {
    /// The games that can open the field, by player: the connection that said so.
    able: HashMap<u64, u64>,
    /// The fields open now.
    asks: HashMap<u64, Ask>,
    signed: HashMap<u64, Signed>,
}

/// A field opened in a player's game.
struct Ask {
    connection: u64,
    token: String,
    until: Instant,
}

/// A player who signed in.
struct Signed {
    connection: u64,
    until: Instant,
}

impl Desk {
    /// Takes the field `token` that `asking` answers: whether it is the one open, in time. It
    /// counts once.
    fn answered(&mut self, asking: &Requester, token: &str, now: Instant) -> bool {
        let player = asking.id.get();
        let theirs = self.asks.get(&player).is_some_and(|ask| {
            ask.connection == asking.connection && token::key_matches(&ask.token, token)
        });
        theirs && self.asks.remove(&player).is_some_and(|ask| now < ask.until)
    }

    fn signed(&self, player: u64, connection: u64, now: Instant) -> bool {
        let signed = self.signed.get(&player);
        signed.is_some_and(|signed| signed.connection == connection && now < signed.until)
    }
}

impl Operators {
    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.desk.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn attempts(&self) -> MutexGuard<'_, Attempts> {
        self.attempts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `player`, on `connection`, signed in with the password and it still counts.
    pub(crate) fn signed(&self, player: u64, connection: u64, now: Instant) -> bool {
        self.desk().signed(player, connection, now)
    }

    /// `player` is the console no more. False when they were not.
    pub(crate) fn sign_out(&self, player: u64) -> bool {
        self.desk().signed.remove(&player).is_some()
    }

    /// `player` left: nothing of theirs is kept.
    pub(crate) fn left(&self, player: u64) {
        let mut desk = self.desk();
        desk.able.remove(&player);
        desk.asks.remove(&player);
        desk.signed.remove(&player);
    }

    /// Writes `what` to the log and to the file, with the time.
    pub(crate) fn note(&self, what: &str) {
        info!("rcon", "{what}");
        let Some(file) = self.audit.get() else {
            return;
        };
        let time = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%:z");
        if let Err(error) = file.add(&format!("{time}  {what}")) {
            warn!("rcon", "the file of who used the console: {error}");
        }
    }
}

impl crate::Server {
    /// The RCON password of secrets.toml. An error says why it is not taken: nobody can sign in
    /// then, and the server runs all the same.
    pub fn set_rcon_password(&self, text: &str) -> Result<(), String> {
        let password = RconPassword::new(text, rcon_password::ROUNDS)?;
        let _ = self.shared.operators.password.set(Arc::new(password));
        Ok(())
    }

    /// Keeps a file at `path` of who used the console from elsewhere, and what they ran.
    pub fn keep_console_audit(&self, path: &std::path::Path) {
        let _ = self.shared.operators.audit.set(AuditFile::at(path));
    }
}

impl Hub {
    /// This player's game can open the field, or not.
    pub(crate) fn console_support(&self, asking: &Requester, shows: bool) {
        let mut desk = self.operators.desk();
        if shows {
            desk.able.insert(asking.id.get(), asking.connection);
        } else {
            desk.able.remove(&asking.id.get());
        }
    }

    /// The owner lets players sign in from the game.
    fn players_may_sign_in(&self) -> bool {
        let convars = self.convars.read().unwrap_or_else(PoisonError::into_inner);
        let set = convars.get(PLAYERS);
        set.and_then(|value| crate::config::switch(value))
            .unwrap_or(true)
    }

    /// `/rcon`: opens the field in the game of `player`, on `connection`. What to tell them when
    /// it does not open.
    pub(crate) fn console_ask(&self, player: u64, connection: u64) -> Result<(), String> {
        if self.operators.password.get().is_none() {
            return Err("This server has no RCON password, so nobody can sign in.".to_owned());
        }
        if !self.players_may_sign_in() {
            return Err("This server lets nobody sign in from the game.".to_owned());
        }
        let asking = Requester {
            id: PlayerId::new(player),
            connection,
        };
        let sources = self.sources_of(&asking);
        let now = Instant::now();
        if let Some(left) = self.operators.attempts().locked(&sources, now) {
            return Err(format!("Too many wrong passwords. {}", again_in(left)));
        }
        if self.operators.desk().able.get(&player) != Some(&connection) {
            return Err("Your game cannot open the password field: update ROME VI.".to_owned());
        }
        self.open_field(&asking, None, now);
        Ok(())
    }

    /// Opens the field in `asking`'s game, the one open before counting no more.
    fn open_field(&self, asking: &Requester, left: Option<u32>, now: Instant) {
        let ask = token::issue();
        self.operators.desk().asks.insert(
            asking.id.get(),
            Ask {
                connection: asking.connection,
                token: ask.clone(),
                until: now + Duration::from_secs(ASK_SECONDS),
            },
        );
        self.tell_console(asking, &ToClient::ConsoleAsk { ask, left });
    }

    /// What a player typed into the field `ask`.
    pub(crate) fn console_sign_in(&self, asking: &Requester, ask: &str, typed: &Typed) {
        let now = Instant::now();
        let told = |result, seconds| {
            self.tell_console(asking, &ToClient::ConsoleTold { result, seconds });
        };
        let password = self.operators.password.get();
        let (Some(password), true) = (password, self.players_may_sign_in()) else {
            return told(SignIn::Late, 0);
        };
        if !self.operators.desk().answered(asking, ask, now) {
            return told(SignIn::Late, 0);
        }
        let sources = self.sources_of(asking);
        let verdict = self
            .operators
            .attempts()
            .judge(&sources, now, || password.is(typed));
        let who = self.console_name(asking.id);
        match verdict {
            Verdict::Right => {
                self.operators.desk().signed.insert(
                    asking.id.get(),
                    Signed {
                        connection: asking.connection,
                        until: now + SIGNED_IN_FOR,
                    },
                );
                self.operators
                    .note(&format!("{who} signed in from the game"));
                told(SignIn::Done, 0);
            }
            Verdict::Wrong(left) => {
                self.operators
                    .note(&format!("{who} gave a wrong password in the game"));
                self.open_field(asking, Some(left), now);
            }
            Verdict::Locked(left) => {
                self.operators.note(&format!(
                    "{who} is locked out of the console: too many wrong passwords"
                ));
                told(SignIn::Locked, left.as_secs());
            }
        }
    }

    /// `Ana · #1`, as the log names a player who uses the console.
    pub(crate) fn console_name(&self, id: PlayerId) -> String {
        format!("{} · #{}", self.world(|world| world.name(id)), id.get())
    }

    /// Whom a wrong password of `asking` counts against: their address and their account.
    fn sources_of(&self, asking: &Requester) -> Vec<Source> {
        let address = {
            let links = self.links.read().unwrap_or_else(PoisonError::into_inner);
            links
                .by_number
                .get(&asking.connection)
                .and_then(romevi_quic::Connection::remote_address)
                .map(|address| Source::address(address.ip()))
        };
        let player = self.world(|world| {
            let seat = world.seats.get(&asking.id)?;
            let account = seat
                .account
                .as_ref()
                .map(|account| format!("account:{account}"));
            account.or_else(|| seat.profile.map(|profile| format!("profile:{profile}")))
        });
        let player = player.unwrap_or_else(|| format!("player:{}", asking.id.get()));
        address
            .into_iter()
            .chain([Source::Player(player)])
            .collect()
    }

    /// Sends `packet` to the game of `asking`, on the connection it asked on only.
    fn tell_console(&self, asking: &Requester, packet: &ToClient) {
        let Ok(packet) = packet.encode() else {
            return;
        };
        let streams = self.streams.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((connection, stream)) = streams.get(&asking.id)
            && *connection == asking.connection
        {
            let _ = stream.send(Outgoing::Packets(packet));
        }
    }
}

/// `Try again in 15 minutes.`
pub(crate) fn again_in(left: Duration) -> String {
    /// Seconds in a minute.
    const MINUTE: u64 = 60;
    match left.as_secs().div_ceil(MINUTE) {
        0 | 1 => "Try again in a minute.".to_owned(),
        minutes => format!("Try again in {minutes} minutes."),
    }
}

#[cfg(test)]
#[path = "operators_tests.rs"]
mod tests;
