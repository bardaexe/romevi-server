// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the resources are asked before the world settles it: a vehicle, a seat or a pickup a
//! game asked for, and the streets' population a game proposed. Each goes to the script host's queue; a full queue refuses it, and a server
//! without resources settles it at once.
use std::collections::BTreeSet;

use romevi_session::Error;
use romevi_session::packet::{Ambient, MAX_STREET_PROPOSALS};

use crate::app::{Hub, Requester};
use crate::world::decisions::Decisions;
use crate::world::entities::Refusal;
use crate::world::rules::streets::street_answer;
use crate::world::streets::{Answer, Asked};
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

    /// `street.propose` from `member`'s game: put to the resources (`romevi:streetEntity`, each
    /// one a hook may refuse), then settled and answered with the order `streetAnswer`.
    pub(crate) fn propose_street(
        &self,
        member: &Requester,
        proposals: &[Ambient],
    ) -> Result<(), Error> {
        if proposals.is_empty() || proposals.len() > MAX_STREET_PROPOSALS {
            return Err(Error::BadFrame);
        }
        let asked = Asked {
            player: member.id,
            connection: member.connection,
            proposals: proposals.to_vec(),
        };
        match self.resources.get() {
            Some(service) => {
                if let Err(asked) = service.street(asked) {
                    let busy = asked
                        .proposals
                        .iter()
                        .map(|p| Answer::Refused(p.reference, Refusal::Busy))
                        .collect();
                    self.dispatch(street_answer(asked.player, busy));
                }
            }
            None => self.settle_street(asked, &BTreeSet::new()),
        }
        Ok(())
    }

    /// The resources answered `asked` (`cancelled`: the references a handler cancelled): the
    /// world settles it within the owner's limits.
    pub(crate) fn settle_street(&self, asked: Asked, cancelled: &BTreeSet<u32>) {
        let (limits, moment) = (self.street_limits(), self.moment());
        let decisions = self.world(|world| world.settle_street(asked, cancelled, limits, moment));
        self.dispatch(decisions);
    }
}
