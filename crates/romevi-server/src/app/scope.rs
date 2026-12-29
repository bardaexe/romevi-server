// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The looks each game is told follow what it shows (`crate::world::views::Scope`): what a view
//! showed noted, the vehicles' looks, the players' sits and the carries that came into it sent,
//! and the orders of these for every game cut to what each shows. The players' looks and weapon attachments are cut the same way
//! where the resources' host hands them on (`crate::resources::host`).
//!
//! Locks: the scope's alone, or under the world's; the streams' after it is let go. A vehicle
//! that came into view is told its look under the world's lock, so a change decided after is
//! sent after it.
use std::collections::BTreeSet;
use std::sync::MutexGuard;

use romevi_session::entity::EntityId;
use romevi_session::packet::ToClient;
use romevi_session::{Order, PlayerId};

use crate::app::Hub;
use crate::world::decisions::Outgoing;
use crate::world::sits::SITS_PER_ORDER;
use crate::world::vehicles::looks::LOOKS_PER_ORDER;
use crate::world::vehicles::parts;
use crate::world::views::Scope;

/// Whether `order` is one the scope cuts.
fn scoped_kind(order: &Order) -> bool {
    matches!(
        order,
        Order::Looks(_)
            | Order::WeaponAttachments(_)
            | Order::VehicleLooks(_)
            | Order::VehicleParts(_)
            | Order::Sits(_)
            | Order::Carries(_)
            | Order::Fastened(_)
    )
}

impl Hub {
    fn scope(&self) -> MutexGuard<'_, Scope> {
        self.scope.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `viewer`'s view showed `players` and `entities`: the looks of the vehicles that came
    /// into it, where its new players sit, and the carries and fastenings it shows now are sent to its game.
    /// Called with the viewer's lock let go.
    pub(crate) fn scope_view(
        &self,
        viewer: PlayerId,
        (players, entities): (BTreeSet<PlayerId>, BTreeSet<EntityId>),
    ) {
        let entered = {
            let mut scope = self.scope();
            let entered = scope.shows(viewer, players, entities);
            if !scope.may_tell(&entered) {
                return;
            }
            entered
        };
        self.world(|world| {
            let looks = &world.vehicle_looks;
            let look = |id| looks.get(id).map(|look| (look.preset, look.parts.clone()));
            let mut scope = self.scope();
            let mut told = if world.fits_parts(viewer) {
                let fitted = |id: &EntityId| world.vehicle_parts.told(*id);
                let entered: Vec<_> = entered.entities.iter().filter_map(fitted).collect();
                parts::orders(&entered)
            } else {
                scope.entered_looks(viewer, &entered, (look, LOOKS_PER_ORDER))
            };
            let sit = |id| world.sits.get(id);
            told.extend(scope.entered_sits(viewer, &entered, (sit, SITS_PER_ORDER)));
            told.extend(scope.carries(viewer, &world.carries.pairs()));
            told.extend(scope.fastened(viewer, &world.fastenings.all()));
            drop(scope);
            for order in told {
                self.send_order(viewer, order);
            }
        });
    }

    /// `viewer` cannot hurt `spared`: their game is told of those its last view showed, when that is
    /// not what it was told before.
    pub(crate) fn tell_spared(&self, viewer: PlayerId, spared: Vec<u64>) {
        let told = self.scope().spared(viewer, spared);
        if let Some(order) = told {
            self.send_order(viewer, order);
        }
    }

    /// `viewer`'s push stream opened or closed: its game is given nothing until its next view.
    pub(crate) fn scope_forget(&self, viewer: PlayerId) {
        self.scope().forget(viewer);
    }

    /// The players `viewer`'s game is shown, as its last view had them.
    pub(crate) fn shown_players(&self, viewer: PlayerId) -> BTreeSet<PlayerId> {
        self.scope().players(viewer)
    }

    /// `orders` (each for one game) and `everyone` (for every game with a push stream) with the
    /// looks cut to what each game shows: the orders of looks for every game become one for
    /// each game that shows any of them.
    pub(crate) fn scope_orders(
        &self,
        orders: Vec<(PlayerId, Order)>,
        everyone: Vec<Order>,
    ) -> (Vec<(PlayerId, Order)>, Vec<Order>) {
        if !orders.iter().any(|(_, order)| scoped_kind(order)) && !everyone.iter().any(scoped_kind)
        {
            return (orders, everyone);
        }
        let games: Vec<PlayerId> = self
            .streams
            .lock()
            .map(|streams| streams.keys().copied().collect())
            .unwrap_or_default();
        let mut scope = self.scope();
        for order in everyone.iter().chain(orders.iter().map(|(_, order)| order)) {
            scope.note(order);
        }
        let mut each: Vec<(PlayerId, Order)> = orders
            .into_iter()
            .filter_map(|(id, order)| Some((id, scope.scoped(id, order)?)))
            .collect();
        let (looks, whole): (Vec<Order>, Vec<Order>) = everyone.into_iter().partition(scoped_kind);
        for order in looks {
            for game in &games {
                if let Some(cut) = scope.scoped(*game, order.clone()) {
                    each.push((*game, cut));
                }
            }
        }
        (each, whole)
    }

    /// `order` on `player`'s push stream, if it has one.
    fn send_order(&self, player: PlayerId, order: Order) {
        let Ok(packet) = ToClient::Order(order).encode() else {
            return;
        };
        if let Ok(streams) = self.streams.lock()
            && let Some((_, stream)) = streams.get(&player)
        {
            let _ = stream.send(Outgoing::Packets(packet));
        }
    }
}
