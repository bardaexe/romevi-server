// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A join the resources decide on (`Player.OnConnecting`): the player waits before their seat,
//! and their control stream is written `HELD` lines (when the message changes, and every
//! [`HELD_EVERY`] unchanged) until the resources let them in or refuse them. A write that
//! fails means their game left: they stop waiting.
use std::{sync::mpsc, time::Duration};

use romevi_session::{Duplex, Error, HELD_EVERY, Held, PlayerId, Wire, held_line};

use crate::{
    app::{Hub, arrivals::Answer},
    identity::arrivals::Newcomer,
};

/// The hook whose handlers decide on a joining player.
pub(crate) const CONNECTING: &str = "Player.OnConnecting";

/// What a player is told when their join could not be put to the resources: never let in
/// unasked (a ban list depends on it).
pub(crate) const BUSY: &str = "The server is busy. Try again.";

/// The longest the first answer waits before a `HELD` line goes anyway: well inside the
/// game's wait for its join's answer (`romevi_session::FRAME_TIMEOUT`), when the resources are
/// slow to hear the join.
const FIRST_WORD: Duration = Duration::from_secs(1);

impl Hub {
    /// Whether a resource listens to [`CONNECTING`]: joins wait for the resources then.
    pub(crate) fn connecting_heard(&self) -> bool {
        self.resources
            .get()
            .is_some_and(|service| service.listens(CONNECTING))
    }

    /// `who` waits for the resources: the seat they let them take, or why not. `HELD` lines
    /// go on `wire` meanwhile.
    pub(crate) fn wait_held<S: Duplex>(
        &self,
        wire: &mut Wire<S>,
        who: Newcomer,
    ) -> Result<(PlayerId, u64, String), Error> {
        let (arrival, answers) = self.arrive(who)?;
        if !self
            .resources
            .get()
            .is_some_and(|service| service.arrive(arrival))
        {
            self.arrival_left(arrival);
            return Err(Error::Refused(BUSY.into()));
        }
        let mut shown = Held {
            message: String::new(),
            progress: None,
        };
        let mut every = FIRST_WORD;
        loop {
            let answer = match answers.recv_timeout(every) {
                Ok(answer) => answer,
                // Unchanged: told again, which keeps the stream alive and finds a game gone.
                Err(mpsc::RecvTimeoutError::Timeout) => Answer::Held(shown.clone()),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(Error::Refused(BUSY.into()));
                }
            };
            match answer {
                Answer::Held(held) => {
                    if let Err(error) = wire.write(&held_line(&held)) {
                        self.gone_while_held(arrival, &answers);
                        return Err(error);
                    }
                    shown = held;
                    every = HELD_EVERY;
                }
                Answer::Seated(id, connection, token) => return Ok((id, connection, token)),
                Answer::Refused(error) => return Err(error),
            }
        }
    }

    /// Arrival `arrival`'s game left while it waited: it stops waiting, and a seat the
    /// resources gave it in the meantime is freed at once.
    fn gone_while_held(&self, arrival: u64, answers: &mpsc::Receiver<Answer>) {
        self.arrival_left(arrival);
        while let Ok(answer) = answers.try_recv() {
            if let Answer::Seated(id, ..) = answer {
                self.world(|lobby| lobby.remove(id));
            }
        }
    }
}
