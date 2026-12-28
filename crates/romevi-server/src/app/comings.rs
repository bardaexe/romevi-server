// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players coming and going, as the running server hears it: a game's goodbye, its launcher's
//! word on it, a start announced before the game is there, and the joins that were refused.
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use romevi_guard_api::facts::Stage;
use romevi_link::Goodbye;
use romevi_quic::Close;
use romevi_session::{Error, PlayerId, validate_name};
use serde_json::Value;

use crate::app::{Hub, Lobby, Seat};
use crate::world::decisions::Decisions;
use crate::world::departures::{Departure, Took, Way};

/// A name's refused joins are said on the console once in this long.
const REFUSED_EVERY: Duration = Duration::from_secs(60);
/// The most names remembered for it; while there are as many, more are not said.
const MAX_REFUSED: usize = 256;

/// What a game's goodbye says of the departure.
fn of_goodbye(goodbye: Goodbye) -> Departure {
    match goodbye {
        Goodbye::Left => Departure::Left(Way::Out),
        Goodbye::OtherServer => Departure::Left(Way::OtherServer),
        Goodbye::LauncherGone => Departure::Left(Way::Launcher),
        Goodbye::Failed => Departure::Failed,
    }
}

/// What a launcher says as it closes its lease (`why`, and the game's exit `code`): none without a
/// reason, or with a word this server does not know.
fn of_close(request: &Value) -> Option<Departure> {
    Some(match request["why"].as_str()? {
        "quit" => Departure::Left(Way::Quit),
        "switch" => Departure::Left(Way::OtherServer),
        "single-player" => Departure::Left(Way::SinglePlayer),
        "crash" => Departure::Crashed(request["code"].as_i64()),
        _ => return None,
    })
}

/// The word a launcher closes a start's lease with once its game joins with one of its own.
const GAME_JOINS: &str = "joins";

/// A game that is starting for this server, as its launcher announced: nobody is seated yet. Ends
/// with a line on the console, whatever ends it.
pub(crate) struct Starting {
    name: String,
    /// How many are starting on this server, this one among them until it is over.
    count: Arc<AtomicUsize>,
    since: Instant,
    over: bool,
}

impl Starting {
    /// `name`'s launcher starts their game for this server, which counts such starts in `count`.
    pub(crate) fn announced(name: &str, count: &Arc<AtomicUsize>) -> Self {
        info!("player", "{name} is connecting: their game is starting");
        count.fetch_add(1, Ordering::AcqRel);
        Self {
            name: name.to_owned(),
            count: Arc::clone(count),
            since: Instant::now(),
            over: false,
        }
    }

    /// The launcher closed the lease of the start with `request`.
    pub(crate) fn closed(mut self, request: &Value) {
        self.over = true;
        info!("player", "{}", self.ending(request, self.since.elapsed()));
    }

    fn ending(&self, request: &Value, after: Duration) -> String {
        let took = Took(after);
        if request["why"].as_str() == Some(GAME_JOINS) {
            return format!("{}'s game has started, after {took}", self.name);
        }
        let departure = of_close(request).unwrap_or(Departure::Unsaid);
        format!(
            "{} while it was starting, after {took}",
            departure.told(&self.name)
        )
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        self.count.fetch_sub(1, Ordering::AcqRel);
        if !self.over {
            info!(
                "player",
                "lost the connection to {}'s launcher while their game was starting, after {}",
                self.name,
                Took(self.since.elapsed())
            );
        }
    }
}

/// The names whose refused join was said lately, and when.
#[derive(Default)]
pub(crate) struct Refused(Mutex<BTreeMap<String, Instant>>);

impl Refused {
    /// Whether a refused join of `name` is said at `now`.
    fn say(&self, name: &str, now: Instant) -> bool {
        let mut said = self.0.lock().unwrap_or_else(|e| e.into_inner());
        said.retain(|_, at| now.saturating_duration_since(*at) < REFUSED_EVERY);
        if said.contains_key(name) || said.len() >= MAX_REFUSED {
            return false;
        }
        said.insert(name.to_owned(), now);
        true
    }
}

/// Whether `connection` (0: none, in its grace) still holds `id`'s seat.
fn holds(lobby: &Lobby, id: PlayerId, connection: u64) -> bool {
    let seat = lobby.seats.get(&id);
    seat.is_some_and(|seat| seat.connection == connection)
}

impl Hub {
    /// What ended the connection numbered `connection` said, if it was a game's goodbye.
    pub(crate) fn goodbye(&self, connection: u64) -> Option<Departure> {
        // Asked with the links let go: the lanes read them for every datagram.
        let quic = {
            let links = self.links.read().unwrap_or_else(|e| e.into_inner());
            links.by_number.get(&connection)?.clone()
        };
        let end = quic.closed()?;
        Goodbye::of(&end).map(of_goodbye)
    }

    /// `id`'s seat, held by `connection` (0: by none, in its grace), is free with `departure`.
    /// False when it is another's by now.
    pub(crate) fn free_left(&self, id: PlayerId, connection: u64, departure: Departure) -> bool {
        // As for a lost connection; a seat in its grace was told then.
        if connection != 0 && self.world(|lobby| holds(lobby, id, connection)) {
            self.observe_seat(id, Stage::Lost);
        }
        let decisions = self.world(|lobby| {
            holds(lobby, id, connection).then(|| {
                let now = Instant::now();
                let mut decisions = Decisions::default();
                lobby.keep_pouch(id, now, true, &mut decisions);
                lobby.depart(id, departure, now);
                decisions
            })
        });
        let freed = decisions.is_some();
        if let Some(decisions) = decisions {
            self.dispatch(decisions);
        }
        freed
    }

    /// A launcher closes the lease `token`, opened for `profile`, with `request`: the seat its own
    /// game holds is free at once. That is the seat taken with the lease, or, on a server that asks
    /// for none, the seat of the same profile (only when the launcher says why).
    pub(crate) fn launcher_closed(&self, token: &str, profile: Option<u64>, request: &Value) {
        let said = of_close(request);
        let required = self.requires_launcher();
        let theirs = |seat: &Seat| match seat.link.launcher.as_deref() {
            Some(lease) => lease == token && (required || said.is_some()),
            None => said.is_some() && profile.is_some() && seat.profile == profile,
        };
        let seat = self.world(|lobby| {
            let (id, seat) = lobby.seats.iter().find(|(_, seat)| theirs(seat))?;
            Some((*id, seat.connection))
        });
        if let Some((id, connection)) = seat
            && self.free_left(id, connection, said.unwrap_or(Departure::Unsaid))
            && connection != 0
        {
            self.hang_up(connection, Close::Launcher);
        }
    }

    /// A join (`hello`, begun at `since`) that came to nothing for `error`: said once in a while
    /// for each name. A game that goes away while it waits has given up.
    pub(crate) fn join_failed(&self, hello: &str, error: &Error, since: Instant) {
        let mut fields = hello.split_whitespace();
        // `JOIN <version> guest <name> ...`
        let name = match (fields.next(), fields.nth(2)) {
            (Some("JOIN"), Some(name)) if validate_name(name).is_ok() => name,
            _ => return,
        };
        let now = Instant::now();
        if !self.refused.say(name, now) {
            return;
        }
        let took = Took(now.saturating_duration_since(since));
        if matches!(error, Error::Io(_)) {
            info!(
                "player",
                "{name} gave up while waiting to be let in, after {took}"
            );
        } else {
            info!("player", "{name} was not let in, after {took}: {error}");
        }
    }

    /// `id`'s game opened its files stream: said while it is still loading after its join.
    pub(crate) fn loads_files(&self, id: PlayerId) {
        let who = self.world(|lobby| {
            lobby.seats.get(&id)?.loading(Instant::now())?;
            Some(lobby.who(id))
        });
        if let Some(who) = who {
            info!("player", "{who} is loading the server's files");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_launchers_word_is_read_and_its_silence_too() {
        let read = |request: Value| of_close(&request);
        assert_eq!(read(json!({ "op": "close" })), None);
        assert_eq!(read(json!({ "op": "close", "why": "tired" })), None);
        let left = [
            ("quit", Way::Quit),
            ("switch", Way::OtherServer),
            ("single-player", Way::SinglePlayer),
        ];
        for (why, way) in left {
            assert_eq!(read(json!({ "why": why })), Some(Departure::Left(way)));
        }
        assert_eq!(
            read(json!({ "why": "crash" })),
            Some(Departure::Crashed(None))
        );
        assert_eq!(
            read(json!({ "why": "crash", "code": 3 })),
            Some(Departure::Crashed(Some(3)))
        );
    }

    #[test]
    fn a_start_ends_in_a_join_or_says_what_became_of_it() {
        let start = Starting::announced("ada", &Arc::default());
        let ending = |request: Value| start.ending(&request, Duration::from_secs(63));
        assert_eq!(
            ending(json!({ "why": "joins" })),
            "ada's game has started, after 1 min 3 s"
        );
        assert_eq!(
            ending(json!({ "why": "quit" })),
            "ada left: they quit the game while it was starting, after 1 min 3 s"
        );
        assert_eq!(
            ending(json!({ "why": "crash", "code": 1 })),
            "ada's game crashed (exit code 1) while it was starting, after 1 min 3 s"
        );
    }

    #[test]
    fn a_name_that_keeps_being_refused_is_said_once_a_minute() {
        let (refused, start) = (Refused::default(), Instant::now());
        assert!(refused.say("ada", start));
        assert!(!refused.say("ada", start + REFUSED_EVERY / 2));
        assert!(refused.say("bob", start + REFUSED_EVERY / 2));
        assert!(refused.say("ada", start + REFUSED_EVERY));
        // Many names at once are not a flood either.
        let later = start + REFUSED_EVERY * 3;
        let said = (0..MAX_REFUSED * 2)
            .filter(|n| refused.say(&format!("n{n}"), later))
            .count();
        assert_eq!(said, MAX_REFUSED);
    }
}
