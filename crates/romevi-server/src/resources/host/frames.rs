// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's text requests (`RESOURCES [start]`, `UI`) answered, their game's answer to a spawn
//! taken, and the push frame of what waits for their game.

use super::{Host, WorldAction};
use crate::resources::catalog;
use romevi_session::{
    Error,
    order::Spawned,
    packet::{self},
    resource,
};
use std::time::{Duration, Instant};

/// The window `resource::MAX_ANSWERS_PER_SECOND` counts a game's answers in.
const ANSWER_WINDOW: Duration = Duration::from_secs(1);

impl Host {
    /// A player's text request: `RESOURCES [start]` or `UI <name>`.
    pub fn frame(&mut self, frame: &str) -> Result<String, Error> {
        let mut words = frame.split_whitespace();
        match words.next() {
            Some("RESOURCES") => self.resources_frame(frame),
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
            _ => Err(Error::BadFrame),
        }
    }

    /// `RESOURCES <start>`: a page of the running resources, from the `start`-th on
    /// (`RESOURCES <total> <start> <list hash> <name>:<version>...`).
    fn resources_frame(&self, frame: &str) -> Result<String, Error> {
        let start = resource::parse_request(frame)?;
        // In name order, so each bundle is looked up, not searched for.
        let running = self.runtime.names();
        let listed: Vec<resource::ResourceInfo> = self
            .bundles
            .iter()
            .filter(|bundle| running.binary_search(&bundle.info.name).is_ok())
            .map(|bundle| bundle.info.clone())
            .collect();
        Ok(resource::answer(&listed, start))
    }

    /// A player's game says it carried out a spawn (`spawned`): counted against its rate, and
    /// taken only when its token is the spawn's that waits.
    pub(super) fn spawned(&mut self, source: u64, spawned: &Spawned) -> Result<(), Error> {
        let now = Instant::now();
        let window = self.answers.entry(source).or_default();
        while window
            .front()
            .is_some_and(|at| now.duration_since(*at) >= ANSWER_WINDOW)
        {
            window.pop_front();
        }
        if window.len() >= resource::MAX_ANSWERS_PER_SECOND {
            return Err(Error::Rate);
        }
        // Counted even when refused below: a game cannot try tokens for free.
        window.push_back(now);
        let prepared = self
            .entries
            .acknowledgement(source, &spawned.token, now)
            .ok_or(Error::Resource)?;
        let connection = self.connections.get(&source).copied().unwrap_or(0);
        self.actions.push(WorldAction::Enter {
            player: source,
            connection,
            prepared,
        });
        Ok(())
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
