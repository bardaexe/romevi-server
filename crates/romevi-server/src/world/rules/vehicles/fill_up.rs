// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A fill-up at one of the game's gas stations. The game only says that its player filled up the
//! vehicle it simulates, and to which level (`vehicle.filled`): a hint. The server judges it from
//! what it knows itself: that the place type is on for the player, that the vehicle is at a station
//! of the server's own list, stands still and has its player beside it, and that its tank holds
//! less than that. The price is for the rise from the server's own level, in a tank of the size the
//! server knows. It is then put to the resources and the balances (`app::money::fill_up`), and
//! the tank rises once it is paid. Whatever is refused, the order `tank` puts the server's level back.
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use romevi_session::fuel::{FUEL_STEPS, fuel_steps};
use serde_json::json;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::Entity;
use crate::world::money::{FillUp, cost};
use crate::world::roster::Requester;
use crate::world::vehicles::stations::at_station;
use crate::world::vehicles::{FILLED_UP, event};

/// The fastest a vehicle still counts as standing, in centimetres a second.
const STANDING: f32 = 100.0;
/// How near the vehicle its player is, in metres: at a pump, or at its wheel.
const BESIDE: f32 = 12.0;
/// A fill-up whose payment is not settled after this long is given up.
pub(crate) const SETTLED_WITHIN: Duration = Duration::from_secs(30);

/// What the owner lets a player do at a pump.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pumps {
    /// The place type is on for them.
    pub open: bool,
    /// What a litre costs, in dollars.
    pub price: f64,
}

/// What becomes of a reported fill-up.
pub(crate) enum Judged {
    /// Not this game's to say, or another one waits for its payment.
    Ignored,
    /// Refused: the server's level goes back into the tank.
    Refused(Box<Decisions>),
    /// It is to be paid, then settled ([`World::settle_fill`]).
    ToPay(FillUp),
}

/// Whether `vehicle` stands still at a gas station, not wrecked.
fn at_a_pump(vehicle: &Entity) -> bool {
    let [x, y, z] = vehicle.body.velocity.map(f32::from);
    !vehicle.dead() && x.hypot(y).hypot(z) <= STANDING && at_station(vehicle.position())
}

impl<L> World<L> {
    /// `vehicle.filled`: `member`'s game says that its player filled up `entity` to `level`.
    pub(crate) fn judge_fill(
        &mut self,
        member: &Requester,
        (entity, level): (u32, f32),
        pumps: Pumps,
        now: Instant,
    ) -> Judged {
        let Some(id) = self.simulated_by(member, entity) else {
            return Judged::Ignored;
        };
        let (Some(from), Some(to)) = (self.fuel(id), fuel_steps(level)) else {
            return Judged::Ignored;
        };
        if self.waits_for_payment(id, now) {
            return Judged::Ignored;
        }
        if !pumps.open || to <= from || !self.beside_a_pump(member.id, id) {
            return Judged::Refused(Box::new(self.fuel_again(member.id, id)));
        }
        let Some(vehicle) = self.entities.get_mut(id) else {
            return Judged::Ignored;
        };
        vehicle.tank.filling = Some(now);
        let litres = self.known_models.tanks.litres(vehicle.model);
        Judged::ToPay(FillUp {
            vehicle: entity,
            from,
            to,
            cost: cost(litres, (from, to), pumps.price),
            asked: now,
        })
    }

    /// Whether a fill-up of vehicle `id` waits for its payment; one that waits too long is over.
    fn waits_for_payment(&self, id: EntityId, now: Instant) -> bool {
        let filling = self.entities.get(id).and_then(|entity| entity.tank.filling);
        filling.is_some_and(|since| now.saturating_duration_since(since) < SETTLED_WITHIN)
    }

    /// Whether vehicle `id` is at a pump with `player` beside it or in it.
    fn beside_a_pump(&self, player: PlayerId, id: EntityId) -> bool {
        let Some(vehicle) = self.entities.get(id) else {
            return false;
        };
        let near = self.pose(player).is_some_and(|pose| {
            let (here, there) = (pose.position(), vehicle.position());
            let [x, y, z] = [0, 1, 2].map(|axis| here[axis] - there[axis]);
            x.hypot(y).hypot(z) <= BESIDE
        });
        near && at_a_pump(vehicle)
    }

    /// Whether `fill` still waits for its payment: its vehicle is there and nobody gave it up.
    pub(crate) fn fill_waits(&self, fill: &FillUp) -> bool {
        EntityId::new(u64::from(fill.vehicle))
            .and_then(|id| self.entities.get(id))
            .is_some_and(|vehicle| vehicle.tank.filling == Some(fill.asked))
    }

    /// `player`'s fill-up was paid (or free), or was not: the tank rises and the resources are told
    /// (`Vehicle.OnFilledUp`), or the server's level goes back into it.
    pub(crate) fn settle_fill(
        &mut self,
        player: PlayerId,
        fill: &FillUp,
        paid: bool,
        now: Instant,
    ) -> Decisions {
        let mut decisions = Decisions::default();
        let Some(id) = EntityId::new(u64::from(fill.vehicle)) else {
            return decisions;
        };
        if self.fill_waits(fill)
            && let Some(vehicle) = self.entities.get_mut(id)
        {
            vehicle.tank.filling = None;
        }
        if !paid {
            return self.fuel_again(player, id);
        }
        // A resource may have put more in it meanwhile.
        let steps = self.fuel(id).map_or(fill.to, |held| held.max(fill.to));
        if self.put_fuel(id, steps, now).is_err() {
            return decisions;
        }
        // In double precision, so a step reads as its decimal (0.35, not 0.3499...).
        let level = |steps| f64::from(steps) / f64::from(FUEL_STEPS);
        let body = json!({
            "vehicle": fill.vehicle,
            "fillUp": {"from": level(fill.from), "to": level(fill.to), "cost": fill.cost},
        });
        decisions
            .resources
            .extend(event(FILLED_UP, body).map(|event| (player.get(), event)));
        decisions
    }
}
