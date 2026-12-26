// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Recordings of players (`player:RecordVoice`, `player:RecordScreen`, `romevi_session::record`):
//! the host begins a
//! script's recording on the shelf, orders it from the player's game, hears the game's answers
//! and tells the resource how it went (`romevi:recordStarted`, `romevi:recordRefused`,
//! `romevi:recordEnded`, then `Recording.OnEnded`). The parts themselves come on the capture
//! streams (`net::capture`), into the same table.

use super::Host;
use crate::resources::recordings::{self as recordings, Done, Of, Shared, Table, lock};
use crate::world::recordings::screen_video;
use romevi_script::Runtime;
use romevi_session::Order;
use romevi_session::permission::Refusal;
use romevi_session::record::{Ask, End, MAX_WHY, Stop};
use romevi_session::screen::Video;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// How many other names are tried when the one a recording would be given is taken.
const NAME_TRIES: u32 = 8;

/// The recordings' table for a host whose data folder is `data`, its primitives installed in
/// `runtime`, and given to the server's capture streams (`world`) when there is a server.
pub(super) fn shared(
    runtime: &mut Runtime,
    data: &std::path::Path,
    world: Option<&Weak<crate::app::Hub>>,
) -> Shared {
    let table = Table::new(data.join(recordings::FOLDER), runtime.convars());
    let shared = Arc::new(Mutex::new(table));
    crate::resources::api::recording::install(runtime, Arc::clone(&shared));
    if let Some(hub) = world.and_then(Weak::upgrade) {
        let _ = hub.recordings.set(Arc::clone(&shared));
    }
    shared
}

/// The name a recording of `player` is given when the script names none: `voice-<player>-<unix
/// seconds>` (or `screen-...`), and a number after it on a later try.
fn default_name(of: Of, player: u64, attempt: u32) -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let word = of.format().word();
    match attempt {
        0 => format!("{word}-{player}-{seconds}"),
        _ => format!("{word}-{player}-{seconds}-{attempt}"),
    }
}

impl Host {
    /// A script's recording `id` of `player`'s microphone (no `video`) or screen (its picture)
    /// for `resource`, named `name` (empty: named here):
    /// begun and ordered, or refused. A screen recording's bitrate is lowered to the owner's
    /// most; `sound` is whether it is to have sound.
    pub(super) fn record(
        &mut self,
        (player, id): (u64, u64),
        resource: String,
        name: String,
        (video, sound): (Option<Video>, bool),
    ) {
        let now = Instant::now();
        let (begun, of) = {
            let mut table = lock(&self.recordings);
            let of = match video {
                None => Of::Voice,
                Some(video) => Of::Screen(screen_video(&table.limits(), video), sound),
            };
            let begun = if name.is_empty() {
                (0..NAME_TRIES)
                    .map(|attempt| default_name(of, player, attempt))
                    .find_map(|name| table.begin((id, player, of), &resource, &name, now).ok())
                    .ok_or_else(|| "no name was free for the recording".to_owned())
            } else {
                table.begin((id, player, of), &resource, &name, now)
            };
            (begun, of)
        };
        if let Err(why) = begun {
            self.runtime
                .fire("romevi:recordRefused", &[json!(id), json!(why)]);
            return;
        }
        let ask = Ask {
            id,
            kind: of.kind(),
            video: of.video(),
            sound: of.sound(),
        };
        if !self.enqueue(player, Order::Record(ask)) {
            lock(&self.recordings).not_ordered(id);
            let why = "the player is not on the server";
            self.runtime
                .fire("romevi:recordRefused", &[json!(id), json!(why)]);
        }
    }

    /// A script asked recording `id` of `resource` to stop: its game is told.
    pub(super) fn record_stop(&mut self, resource: &str, id: u64) {
        let player = lock(&self.recordings).stop(resource, id, Instant::now());
        if let Some(player) = player {
            self.enqueue(player, Order::RecordStop(Stop { id }));
        }
    }

    /// `source`'s game started recording `id`; `silent` is why it has no sound though it was asked
    /// for with it, if so.
    pub(super) fn record_started(&mut self, source: u64, id: u64, silent: Option<&str>) {
        let (started, of) = {
            let mut table = lock(&self.recordings);
            (table.started(source, id, Instant::now()), table.of(id))
        };
        let (Some(resource), Some(of)) = (started, of) else {
            return;
        };
        let silent = silent.map(plain_words);
        if let Some(why) = &silent {
            crate::info!(
                "recordings",
                "a recording of {resource} has no sound: {why}"
            );
        }
        let heard = of == Of::Voice || (of.sound() && silent.is_none());
        let name = self.recording_name(id);
        let args = [json!(id), json!(name), json!(heard), json!(silent)];
        self.runtime.fire("romevi:recordStarted", &args);
    }

    /// The whole name of recording `id`, as the table has it.
    fn recording_name(&self, id: u64) -> String {
        lock(&self.recordings).name_of(id).unwrap_or_default()
    }

    /// `source`'s game refused recording `id`, for `why`.
    pub(super) fn record_refused(&mut self, source: u64, id: u64, why: &str) {
        let refused = {
            let mut table = lock(&self.recordings);
            let of = table.of(id);
            table.refused(source, id).and(of)
        };
        let Some(of) = refused else {
            return;
        };
        self.runtime.fire(
            "romevi:recordRefused",
            &[json!(id), json!(refusal(of, why))],
        );
    }

    /// `source`'s game ended recording `id`.
    pub(super) fn record_ended(&mut self, source: u64, id: u64, end: End) {
        lock(&self.recordings).ended(source, id, end.word(), Instant::now());
    }

    /// What is due of the recordings at `now`: games told to stop the recordings the server
    /// ended, and the scripts told of those done.
    pub fn recordings_maintain(&mut self, now: Instant) {
        let (stops, done) = lock(&self.recordings).due(now);
        for (player, id) in stops {
            self.enqueue(player, Order::RecordStop(Stop { id }));
        }
        for done in done {
            self.tell_done(done);
        }
    }

    /// Resource `name` stopped: its recordings end, and their games are told.
    pub(super) fn recordings_stopped(&self, name: &str) {
        lock(&self.recordings).resource_stopped(name, Instant::now());
    }

    fn tell_done(&mut self, done: Done) {
        match done {
            Done::Refused { id, why, .. } => {
                let why = if why == "left" {
                    "the player left".to_owned()
                } else {
                    why
                };
                self.runtime
                    .fire("romevi:recordRefused", &[json!(id), json!(why)]);
            }
            Done::Ended {
                id,
                reason,
                file,
                resource,
            } => {
                let file = file.map_or(Value::Null, |info| {
                    json!({ "name": info.name, "kind": info.format.word(), "bytes": info.bytes,
                        "seconds": info.seconds })
                });
                crate::info!("recordings", "a recording of {resource} ended ({reason})");
                let args = [json!(id), json!(reason), file];
                self.runtime.fire("romevi:recordEnded", &args);
                self.runtime.fire("Recording.OnEnded", &args);
            }
        }
    }
}

/// What a script hears of a game's refusal of a recording of `of`: the player's in its own words,
/// anything else as the game said it.
fn refusal(of: Of, why: &str) -> String {
    if Refusal::is(why, of.kind().words()) {
        return why.to_owned();
    }
    format!("the player's game did not record: {}", plain_words(why))
}

/// A game's words as they may be shown: one line, no longer than they may be.
fn plain_words(why: &str) -> String {
    why.chars()
        .filter(|c| !c.is_control())
        .take(MAX_WHY)
        .collect()
}

#[cfg(test)]
#[path = "recordings_tests.rs"]
mod tests;
