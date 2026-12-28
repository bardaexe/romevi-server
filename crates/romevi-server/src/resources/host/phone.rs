// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own phone for the resources: what the games report taken, the registry's setups
//! and pictures queued for the games, and its hooks fired (`crate::world::phone`).

use super::Host;
use crate::resources::api::phone;
use romevi_session::packet::{ToClient, ToServer};
use romevi_session::phone::apps::Content;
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
                ToServer::PhoneAppsSupport { shows } => registry.supports_apps(source, *shows),
                ToServer::PhoneAct(done) => registry.acted(source, done.clone(), now),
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
        let defaults = phone::defaults(self.world.as_ref());
        let (out, packets, fired) = {
            let mut registry = phone::lock(&self.phones);
            registry.flush(&defaults);
            (
                registry.take_out(),
                registry.take_packets(),
                registry.take_fired(),
            )
        };
        let any = !out.is_empty() || !packets.is_empty() || !fired.is_empty();
        for (player, order) in out {
            self.enqueue(player, order);
        }
        for (player, packet) in packets {
            self.missing_pages(&packet);
            if let Ok(target) = i64::try_from(player) {
                self.send(target, &packet);
            }
        }
        for fired in fired {
            let (hook, args) = fired.hook();
            self.runtime.fire(hook, &args);
        }
        any
    }

    /// A warning for each app whose page its resource does not list: the games would show nothing.
    fn missing_pages(&self, packet: &ToClient) {
        let ToClient::PhoneApps { apps } = packet else {
            return;
        };
        for shown in apps {
            let Content::Page { resource, page, .. } = &shown.content else {
                continue;
            };
            let listed = self.bundles.iter().any(|bundle| {
                bundle.info.name == *resource && bundle.manifest.dui_pages.contains(page)
            });
            if !listed {
                warn!(
                    "resource",
                    "{resource}: the phone app's page '{page}' is not one of its `dui_pages`, so no game shows it: add it to manifest.lua"
                );
            }
        }
    }
}
