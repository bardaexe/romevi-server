// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A headless player on a seat: its connection, its push stream and its [`Pilot`], stepped by
//! its owner with the time passed in.

use super::pilot::Pilot;
use super::streets::{Recording, Streets};
use crate::{Connection, Listener};
use romevi_session::packet::{ToClient, ToServer};
use romevi_session::{Error, PlayerId, Pushed, Update};
use std::time::Duration;

/// How long a step waits for the server's view of its sync.
pub const VIEW_WAIT: Duration = Duration::from_secs(5);

/// A headless player in a server's world.
pub struct Bot {
    connection: Connection,
    pushes: Listener,
    pilot: Pilot,
    /// The server's world it said it is in, and its syncs' number.
    epoch: u64,
    sequence: u32,
    /// The newest view.
    view: Option<Update>,
    /// The streets it plays back as its own.
    streets: Option<Streets>,
    /// The streets around it, written down; the lines not taken yet.
    recording: Option<(Recording, Vec<String>)>,
}

impl Bot {
    /// Enter the server's world on a seat `connection` just took: say the game is in free roam
    /// and open the push stream. `pilot` decides from then on.
    pub fn enter(mut connection: Connection, mut pilot: Pilot) -> Result<Self, Error> {
        connection.report_loaded(0)?;
        pilot.joined(connection.player_id);
        let pushes = connection.listen()?;
        Ok(Self {
            connection,
            pushes,
            pilot,
            epoch: 0,
            sequence: 0,
            view: None,
            streets: None,
            recording: None,
        })
    }

    /// Say that this bot's voice may be recorded, as the game of a player who allowed it does.
    pub fn allow_voice_recording(&mut self) -> Result<(), Error> {
        self.connection
            .push(&ToServer::VoiceRecordable { on: true })
    }

    /// Play `streets` back as this bot's own from the first step on.
    pub fn play(&mut self, streets: Streets) {
        self.streets = Some(streets);
    }

    /// Write the streets around it down from the next step on.
    pub fn record(&mut self) {
        self.recording = Some(Default::default());
    }

    /// The recording's lines since the last call.
    pub fn recorded(&mut self) -> Vec<String> {
        self.recording
            .as_mut()
            .map(|(_, lines)| std::mem::take(lines))
            .unwrap_or_default()
    }

    /// How many of the streets it plays the server took, and how many proposals it refused.
    pub fn streets(&self) -> Option<(usize, u32)> {
        self.streets.as_ref().map(Streets::count)
    }

    /// The seat's number.
    pub fn player_id(&self) -> PlayerId {
        self.connection.player_id
    }

    pub fn pilot(&self) -> &Pilot {
        &self.pilot
    }

    /// What happened since the last call, a line each.
    pub fn notes(&mut self) -> Vec<String> {
        self.pilot.notes()
    }

    /// The newest view the server sent.
    pub fn view(&self) -> Option<&Update> {
        self.view.as_ref()
    }

    /// Why the connection ended, once it has.
    pub fn closed(&self) -> Option<Error> {
        self.connection.closed()
    }

    /// One step at `now` (from the bot's start): the orders that came carried out and answered,
    /// what the pilot asks pushed, and one sync sent, waiting up to [`VIEW_WAIT`] for its view.
    pub fn step(&mut self, now: Duration) -> Result<(), Error> {
        self.orders(now)?;
        let turn = self.pilot.tick(now, self.view.as_ref());
        if !turn.send.is_empty() {
            self.connection.push_all(&turn.send)?;
        }
        let (proposals, reports) = self
            .streets
            .as_mut()
            .map(|streets| streets.step(now, self.view.as_ref()))
            .unwrap_or_default();
        for proposal in &proposals {
            self.connection.push(proposal)?;
        }
        self.sequence = self.sequence.wrapping_add(1);
        let update = self.connection.synchronize_waiting(
            self.epoch,
            self.sequence,
            Some(turn.pose),
            &reports,
            VIEW_WAIT,
        )?;
        // Another world (the server's world was reset): in it, in free roam, at once.
        if update.world_epoch != self.epoch {
            self.epoch = update.world_epoch;
            self.connection.report_loaded(self.epoch)?;
        }
        if let Some((recording, lines)) = &mut self.recording {
            let (line, ask) = recording.view(&update, now);
            lines.push(line);
            if let Some(ask) = ask {
                self.connection.push(&ask)?;
            }
        }
        self.view = Some(update);
        Ok(())
    }

    /// The orders pushed since the last step, each carried out, and the answers pushed.
    fn orders(&mut self, now: Duration) -> Result<(), Error> {
        let mut answers = Vec::new();
        while let Some(pushed) = self.pushes.take() {
            let packets = match pushed {
                Pushed::Packets(packets) => packets,
                Pushed::Closed(error) => return Err(error),
            };
            for packet in packets {
                if let ToClient::Order(order) = packet {
                    if let Some(streets) = &mut self.streets {
                        streets.heard(&order);
                    }
                    if let Some((recording, lines)) = &mut self.recording {
                        lines.extend(recording.heard(&order));
                    }
                    answers.extend(self.pilot.heard(&order, now));
                }
            }
        }
        // Each on its own: one the server refuses does not take the others along.
        for answer in answers {
            self.connection.push(&answer)?;
        }
        Ok(())
    }
}
