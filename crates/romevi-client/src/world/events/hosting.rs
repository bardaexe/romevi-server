// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where this game is with the event it hosts: started, answered, told to leave, over. No game
//! calls here.

use romevi_session::packet::{EventReport, ToServer};

/// Why an event this game hosted is to leave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Leave {
    /// The server did not take it: the reason's code.
    Refused(u32),
    /// The server ended it.
    Ended(String),
    /// The session ended.
    SessionOver,
}

/// The event this game hosts, as the server knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held {
    /// This game's number for it.
    reference: u32,
    /// The server's, once it took the event.
    event: Option<u32>,
    /// It was told to leave: nothing more is said to the server.
    leaving: bool,
}

/// The hosting of this game.
#[derive(Debug, Default)]
pub(super) struct Hosting {
    /// The last reference given.
    references: u32,
    held: Option<Held>,
}

impl Hosting {
    pub(super) const fn new() -> Self {
        Self {
            references: 0,
            held: None,
        }
    }

    /// The game started an event of `program` at `entry`: what the server is told.
    pub(super) fn started(&mut self, program: u32, entry: u32) -> ToServer {
        self.references = self.references.wrapping_add(1).max(1);
        self.held = Some(Held {
            reference: self.references,
            event: None,
            leaving: false,
        });
        ToServer::EventReport(EventReport::Started {
            reference: self.references,
            program,
            entry,
        })
    }

    /// The server took the event numbered `reference` as `event`; whether it is the one hosted.
    pub(super) fn accepted(&mut self, reference: u32, event: u32) -> bool {
        match &mut self.held {
            Some(held) if held.reference == reference && !held.leaving => {
                held.event = Some(event);
                true
            }
            _ => false,
        }
    }

    /// The server did not take the event numbered `reference`: whether it has to leave now.
    pub(super) fn refused(&mut self, reference: u32) -> bool {
        self.leave_if(|held| held.reference == reference)
    }

    /// The server ended `event`: whether it has to leave now.
    pub(super) fn ended_by_server(&mut self, event: u32) -> bool {
        self.leave_if(|held| held.event == Some(event))
    }

    /// The session is over: whether something has to leave now.
    pub(super) fn session_over(&mut self) -> bool {
        self.leave_if(|_| true)
    }

    fn leave_if(&mut self, which: impl Fn(&Held) -> bool) -> bool {
        match &mut self.held {
            Some(held) if !held.leaving && which(held) => {
                held.leaving = true;
                true
            }
            _ => false,
        }
    }

    /// The event's script is gone: what the server is told, unless it ended the event itself.
    pub(super) fn over(&mut self) -> Option<ToServer> {
        let held = self.held.take()?;
        (!held.leaving).then_some(ToServer::EventReport(EventReport::Ended {
            reference: held.reference,
        }))
    }

    /// The server's id of the event hosted, once it took it and while it does not leave.
    pub(super) fn event(&self) -> Option<u32> {
        self.held.filter(|held| !held.leaving)?.event
    }

    /// Whether an event is hosted, leaving ones too.
    pub(super) fn holds(&self) -> bool {
        self.held.is_some()
    }
}
