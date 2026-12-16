// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's text requests (`RESOURCES`, `EVENT`, `UI`) answered, and the push frame of
//! what waits for their game.

use super::{Host, WorldAction};
use crate::resources::{
    catalog::{self, Bundle},
    entry,
};
use romevi_session::{
    Error, FRAME_LIMIT,
    packet::{self},
    resource::{self, Event},
};
use std::time::{Duration, Instant};

/// The window `resource::MAX_EVENTS_PER_SECOND` counts a game's events in.
const EVENT_WINDOW: Duration = Duration::from_secs(1);

impl Host {
    /// A player's text request: `RESOURCES`, `UI <name>` or `EVENT <name> <payload>`.
    pub fn frame(&mut self, source: u64, frame: &str) -> Result<String, Error> {
        let mut words = frame.split_whitespace();
        match words.next() {
            Some("RESOURCES") if words.next().is_none() => self.resources_frame(),
            Some("UI") => {
                let (Some(name), None) = (words.next(), words.next()) else {
                    return Err(Error::BadFrame);
                };
                Ok(self
                    .bundle(name)?
                    .ui
                    .as_ref()
                    .map_or_else(|| "UI 0 -".to_owned(), catalog::Ui::frame))
            }
            Some("EVENT") => {
                let (Some(name), Some(payload)) = (words.next(), words.next()) else {
                    return Err(Error::BadFrame);
                };
                let event = Event::from_request(name, payload)?;
                if words.next().is_some() || !self.players.contains_key(&source) {
                    return Err(Error::BadFrame);
                }
                self.event_frame(source, &event)
            }
            _ => Err(Error::BadFrame),
        }
    }

    /// `RESOURCES <count> <name>:<version>...`: the running resources.
    fn resources_frame(&self) -> Result<String, Error> {
        let running = self.runtime.names();
        let listed: Vec<&Bundle> = self
            .bundles
            .iter()
            .filter(|bundle| running.contains(&bundle.info.name))
            .collect();
        let mut answer = format!("RESOURCES {}", listed.len());
        for bundle in listed {
            answer.push(' ');
            answer.push_str(&bundle.info.name);
            answer.push(':');
            answer.push_str(&bundle.info.version_hash);
        }
        if answer.len() > FRAME_LIMIT {
            return Err(Error::Resource);
        }
        Ok(answer)
    }

    /// An event a player's game sent: counted against its rate, and taken only when it is the
    /// framework's answer to a spawn.
    fn event_frame(&mut self, source: u64, event: &Event) -> Result<String, Error> {
        let now = Instant::now();
        let window = self.events.entry(source).or_default();
        while window
            .front()
            .is_some_and(|at| now.duration_since(*at) >= EVENT_WINDOW)
        {
            window.pop_front();
        }
        if window.len() >= resource::MAX_EVENTS_PER_SECOND {
            return Err(Error::Rate);
        }
        // Counted even when refused below: a game cannot try names for free.
        window.push_back(now);
        // Only the framework's own answer is taken: resources do not hear games'
        // events.
        if event.name != entry::SPAWNED {
            return Err(Error::BadFrame);
        }
        let prepared = self
            .entries
            .acknowledgement(source, &event.args, now)
            .ok_or(Error::Resource)?;
        let connection = self.connections.get(&source).copied().unwrap_or(0);
        self.actions.push(WorldAction::Enter {
            player: source,
            connection,
            prepared,
        });
        Ok("OK".to_owned())
    }

    /// The packets that wait for `source`'s game, oldest first, one a line: as many as fit in
    /// one frame of the push stream (always at least one), or nothing.
    pub(in crate::resources) fn pull(&mut self, source: u64) -> Vec<u8> {
        let Some((queue, bytes)) = self.packets.get_mut(&source) else {
            return Vec::new();
        };
        let mut answer = Vec::new();
        while let Some(next) = queue.front() {
            if !answer.is_empty() {
                if answer.len() + 1 + next.len() > packet::MAX_PACKET {
                    break;
                }
                answer.push(b'\n');
            }
            *bytes = bytes.saturating_sub(next.len());
            answer.extend_from_slice(next);
            queue.pop_front();
        }
        answer
    }
}
