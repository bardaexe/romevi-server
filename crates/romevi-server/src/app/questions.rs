// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the resources are asked before the world settles it: a vehicle, a seat or a pickup a
//! game asked for. Each goes to the script host's queue; a full queue refuses it, and a server
//! without resources settles it at once.
use romevi_session::Error;

use crate::app::{Hub, Requester};
use crate::world::decisions::Decisions;
use crate::world::entities::Refusal;
use crate::world::vehicles::Pending;

impl Hub {
    /// A decision a game asked for: checked, then put to the resources (or settled at once
    /// without them).
    pub(crate) fn ask(&self, pending: Pending) {
        let moment = self.moment();
        let (asked, decisions) = self.world(|world| world.ask(pending, moment));
        self.dispatch(decisions);
        if let Some(pending) = asked {
            self.put_to_resources(pending);
        }
    }

    /// Put a checked decision to the resources; without them it is settled at once.
    pub(crate) fn put_to_resources(&self, pending: Pending) {
        match self.resources.get() {
            Some(service) => {
                if let Err(pending) = service.decide(pending) {
                    warn!(
                        "vehicle",
                        "the resources' queue is full; a vehicle decision was refused"
                    );
                    let mut decisions = Decisions::default();
                    pending.refused(Refusal::Busy, &mut decisions);
                    self.dispatch(decisions);
                }
            }
            None => self.settle(pending, false),
        }
    }

    /// The resources answered `pending` (`refused` if one cancelled): the world checks it again
    /// and decides.
    pub(crate) fn settle(&self, pending: Pending, refused: bool) {
        let moment = self.moment();
        let decisions = self.world(|world| world.settle(pending, refused, moment));
        self.dispatch(decisions);
    }

    /// `pickup.take` from `member`'s game: checked, put to the resources, settled.
    pub(crate) fn take_pickup(&self, member: &Requester, entity: u32) -> Result<(), Error> {
        let moment = self.moment();
        let (asked, decisions) = self.world(|world| world.take_pickup(member, entity, moment))?;
        self.dispatch(decisions);
        if let Some(pending) = asked {
            self.put_to_resources(pending);
        }
        Ok(())
    }
}
