// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Carries what the rules decided out: orders to the games' push streams, events to the
//! resources, the games' world sent again.
use crate::app::Hub;
use crate::world::decisions::{Decisions, Outgoing};
use romevi_session::order::FlightRecord;
use romevi_session::packet::ToClient;
use romevi_session::{Order, PlayerId};

impl Hub {
    /// Run a rule that decides or refuses under the world's lock, then carry out what it
    /// decided.
    pub(crate) fn decide<E>(
        &self,
        rule: impl FnOnce(&mut crate::app::Lobby) -> Result<Decisions, E>,
    ) -> Result<(), E> {
        let decisions = self.world(rule)?;
        self.dispatch(decisions);
        Ok(())
    }

    /// Run a rule that decides a value (an entity it made, a group it added) or refuses under
    /// the world's lock, then carry out what it decided.
    pub(crate) fn decide_returning<T, E>(
        &self,
        rule: impl FnOnce(&mut crate::app::Lobby) -> Result<(T, Decisions), E>,
    ) -> Result<T, E> {
        let (value, decisions) = self.world(rule)?;
        self.dispatch(decisions);
        Ok(value)
    }

    /// Run a rule under the world's lock and carry out what it decided in its turn among the
    /// syncs' decisions ([`crate::app::turnstile`]): for what a sync on a lane may go on with or
    /// take back at once, such as a street event. Never from within [`Hub::dispatch`], which may
    /// hold a turn of its own.
    pub(crate) fn in_turn<T>(
        &self,
        rule: impl FnOnce(&mut crate::app::Lobby) -> (T, Decisions),
    ) -> T {
        let (value, decisions, ticket) = self.world(|world| {
            let (value, decisions) = rule(world);
            let ticket = (!decisions.is_empty()).then(|| self.turnstile.ticket());
            (value, decisions, ticket)
        });
        if let Some(ticket) = ticket {
            ticket.wait();
            self.dispatch(decisions);
        }
        value
    }

    /// [`Hub::decide`], carried out in its turn ([`Hub::in_turn`]).
    pub(crate) fn decide_in_turn<E>(
        &self,
        rule: impl FnOnce(&mut crate::app::Lobby) -> Result<Decisions, E>,
    ) -> Result<(), E> {
        self.in_turn(|world| match rule(world) {
            Ok(decisions) => (Ok(()), decisions),
            Err(refused) => (Err(refused), Decisions::default()),
        })
    }

    /// Ask `player`'s game (none: every game) to write its flight recorder now. False when no
    /// such player is on the server.
    pub(crate) fn ask_flight_record(&self, player: Option<PlayerId>) -> bool {
        let order = Order::FlightRecord(FlightRecord {});
        let mut decisions = Decisions::default();
        match player {
            None => decisions.everyone.push(order),
            Some(id) => {
                let here = self.world(|world| world.seats.contains_key(&id));
                if !here {
                    return false;
                }
                decisions.order([id], &order);
            }
        }
        self.dispatch(decisions);
        true
    }

    /// Carry out what was decided: each order on its player's push stream, the orders for every
    /// game on each push stream, the events to the resources, the games sent their world
    /// again, then the harms put to the resources. Called with the world's lock let go.
    pub(crate) fn dispatch(&self, decisions: Decisions) {
        let Decisions {
            orders,
            everyone,
            resources,
            worlds,
            unlocks,
            harms,
            findings,
            models,
            gains,
            pouches,
        } = decisions;
        self.observe_orders(&orders, &everyone);
        if self.guard.feed.is_open() && Self::held_changed(&everyone, &resources) {
            self.observe_held();
        }
        self.keep_ammo(&pouches);
        if !models.is_empty() {
            self.keep_models(&models);
        }
        for finding in findings {
            info!("player", "{finding}");
            self.rule_found(&finding);
        }
        // The looks go only to the games that show what they are of.
        let (orders, everyone) = self.scope_orders(orders, everyone);
        if !orders.is_empty()
            && let Ok(streams) = self.streams.lock()
        {
            for (id, order) in orders {
                let packet = ToClient::Order(order).encode();
                if let (Some((_, stream)), Ok(packet)) = (streams.get(&id), packet) {
                    let _ = stream.send(Outgoing::Packets(packet));
                }
            }
        }
        if !everyone.is_empty()
            && let Ok(streams) = self.streams.lock()
        {
            for order in everyone {
                let Ok(packet) = ToClient::Order(order).encode() else {
                    continue;
                };
                for (_, stream) in streams.values() {
                    let _ = stream.send(Outgoing::Packets(packet.clone()));
                }
            }
        }
        if let Some(service) = self.resources.get()
            && !service.events(resources)
        {
            error!(
                "server",
                "too much waits for the resources; a server event was dropped"
            );
        }
        let worlds = worlds.into_iter().map(|player| (player, Outgoing::World));
        let unlocks = unlocks
            .into_iter()
            .map(|player| (player, Outgoing::Unlocks));
        self.ask_streams(worlds.chain(unlocks).collect());
        self.put_harms(harms);
        self.put_gains(gains);
    }

    /// Ask each player's push stream to send what it names again.
    fn ask_streams(&self, asked: Vec<(PlayerId, Outgoing)>) {
        if asked.is_empty() {
            return;
        }
        if let Ok(streams) = self.streams.lock() {
            for (player, what) in asked {
                if let Some((_, stream)) = streams.get(&player) {
                    let _ = stream.send(what);
                }
            }
        }
    }
}
