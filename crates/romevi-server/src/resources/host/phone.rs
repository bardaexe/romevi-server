// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own phone for the resources: what the games report taken, the registry's setups
//! and pictures queued for the games, and its hooks fired (`crate::world::phone`).

use super::Host;
use crate::resources::api::phone;
use romevi_session::packet::ToServer;
use std::time::Instant;

impl Host {
    /// A phone report of `source`'s game. False when `packet` is not one.
    pub(super) fn phone_report(&mut self, source: u64, packet: &ToServer) -> bool {
        let now = Instant::now();
        {
            let mut registry = phone::lock(&self.phones);
            match packet {
                ToServer::PhoneSupport(support) => {
                    if !support.apps || !support.pictures {
                        info!(
                            "resource",
                            "#{source}'s game cannot show all of the phone (apps {}, pictures {}): resources are told 'unsupported'",
                            support.apps,
                            support.pictures
                        );
                    }
                    registry.support(source, *support);
                }
                ToServer::PhoneState { state } => registry.reported_state(source, *state, now),
                ToServer::PhoneEvent(event) => registry.event(source, event.clone(), now),
                _ => return false,
            }
        }
        self.phone_outgoing();
        true
    }

    /// The setups and pictures that changed, queued for the games; the phone's hooks fired.
    /// Whether there was anything.
    pub(super) fn phone_outgoing(&mut self) -> bool {
        let (defaults, problems) = phone::defaults(self.world.as_ref());
        if self.phone_problems != problems {
            for problem in &problems {
                warn!("resource", "{problem}");
            }
            self.phone_problems = problems;
        }
        let world = self.world.clone();
        let (out, fired) = {
            let mut registry = phone::lock(&self.phones);
            registry.flush(&defaults, |id| phone::on(world.as_ref(), id));
            (registry.take_out(), registry.take_fired())
        };
        let any = !out.is_empty() || !fired.is_empty();
        for (player, order) in out {
            self.enqueue(player, order);
        }
        for fired in fired {
            let (hook, args) = fired.hook();
            self.runtime.fire(hook, &args);
        }
        any
    }
}
