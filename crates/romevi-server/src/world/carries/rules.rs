// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The carries kept, the checks of a new one and of one held, and the order every game is told.

use std::collections::BTreeMap;

use romevi_session::order::{Carries as Told, Order};

/// How near (metres) a carrier must be to the player they pick up, by the server's last poses.
pub(crate) const REACH: f32 = 3.0;
/// How far apart (metres) a carrier and the player they carry may drift before the carry ends:
/// the carried player's game shows them on its copy of the carrier, which is drawn a little
/// behind, so the two poses the server holds differ by a stride or two at a run. Much farther is
/// a teleport or a game that no longer shows the carry.
pub(crate) const BREAK: f32 = 10.0;

/// What the world knows of one player, for the checks of a carry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Body {
    /// Where they are, by their last accepted pose.
    pub(crate) at: [f32; 3],
    pub(crate) alive: bool,
    pub(crate) bucket: u32,
    /// They sit in a vehicle (a shared one, or one their game reports riding).
    pub(crate) in_vehicle: bool,
}

/// One side of a carry, kept so the hooks can name them after they left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Party {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) account: Option<String>,
}

/// A carry the server keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Carry {
    pub(crate) carrier: Party,
    pub(crate) carried: Party,
    /// The resource that started it: it ends when that resource stops.
    pub(crate) resource: String,
}

/// Why a carry was not started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// A player and themselves.
    Same,
    /// One of the two is not here (no seat, or a connection that ended).
    Gone,
    /// One of the two is not in the world (not spawned, or no pose yet).
    NotSpawned,
    /// One of the two is dead.
    Dead,
    /// One of the two sits in a vehicle.
    Vehicle,
    /// The two are in different routing buckets.
    Bucket,
    /// The two are farther apart than [`REACH`].
    Far,
    /// One of the two already carries someone or is carried.
    Busy,
}

/// Why a carry ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ended {
    /// A resource dropped it.
    Dropped,
    /// Its resource stopped.
    Stopped,
    Died,
    /// One of the two left, or was taken out of the world.
    Left,
    Vehicle,
    Bucket,
    Teleported,
    /// The two drifted farther apart than [`BREAK`].
    Far,
}

impl Refused {
    /// The word scripts hear.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Refused::Same => "same",
            Refused::Gone => "gone",
            Refused::NotSpawned => "not-spawned",
            Refused::Dead => "dead",
            Refused::Vehicle => "in-vehicle",
            Refused::Bucket => "bucket",
            Refused::Far => "too-far",
            Refused::Busy => "taken",
        }
    }
}

impl Ended {
    /// The word scripts hear.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Ended::Dropped => "dropped",
            Ended::Stopped => "stopped",
            Ended::Died => "died",
            Ended::Left => "left",
            Ended::Vehicle => "in-vehicle",
            Ended::Bucket => "bucket",
            Ended::Teleported => "teleported",
            Ended::Far => "too-far",
        }
    }
}

fn distance(one: [f32; 3], other: [f32; 3]) -> f32 {
    one.iter()
        .zip(other)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f32>()
        .sqrt()
}

/// What keeps two bodies from being in a carry, beside the distance: the first that holds.
fn apart(carrier: Option<Body>, carried: Option<Body>) -> Result<(Body, Body), Ended> {
    let (Some(carrier), Some(carried)) = (carrier, carried) else {
        return Err(Ended::Left);
    };
    if !carrier.alive || !carried.alive {
        return Err(Ended::Died);
    }
    if carrier.in_vehicle || carried.in_vehicle {
        return Err(Ended::Vehicle);
    }
    if carrier.bucket != carried.bucket {
        return Err(Ended::Bucket);
    }
    Ok((carrier, carried))
}

/// Every carry the server keeps, by the player carried.
#[derive(Debug, Default)]
pub(crate) struct Carries {
    by_carried: BTreeMap<u64, Carry>,
}

impl Carries {
    pub(crate) fn is_empty(&self) -> bool {
        self.by_carried.is_empty()
    }

    /// The carry `player` is in, as carrier or carried.
    pub(crate) fn of(&self, player: u64) -> Option<&Carry> {
        self.by_carried.get(&player).or_else(|| {
            self.by_carried
                .values()
                .find(|carry| carry.carrier.id == player)
        })
    }

    /// Whether `carrier` may pick up `carried`, given what the world knows of each (none: not in
    /// the world).
    pub(crate) fn admit(
        &self,
        (carrier, carrier_body): (u64, Option<Body>),
        (carried, carried_body): (u64, Option<Body>),
    ) -> Result<(), Refused> {
        if carrier == carried {
            return Err(Refused::Same);
        }
        let (carrier_body, carried_body) =
            apart(carrier_body, carried_body).map_err(|ended| match ended {
                Ended::Died => Refused::Dead,
                Ended::Vehicle => Refused::Vehicle,
                Ended::Bucket => Refused::Bucket,
                _ => Refused::Gone,
            })?;
        if distance(carrier_body.at, carried_body.at) > REACH {
            return Err(Refused::Far);
        }
        if self.of(carrier).is_some() || self.of(carried).is_some() {
            return Err(Refused::Busy);
        }
        Ok(())
    }

    /// Keep `carry` (checked by [`Carries::admit`]).
    pub(crate) fn start(&mut self, carry: Carry) {
        self.by_carried.insert(carry.carried.id, carry);
    }

    /// The carry `player` is in, taken out.
    pub(crate) fn take(&mut self, player: u64) -> Option<Carry> {
        let carried = self.of(player)?.carried.id;
        self.by_carried.remove(&carried)
    }

    /// Why a carry held now ends, given what the world knows of its two players; none while it
    /// holds.
    pub(crate) fn broken(carrier: Option<Body>, carried: Option<Body>) -> Option<Ended> {
        match apart(carrier, carried) {
            Err(ended) => Some(ended),
            Ok((carrier, carried)) => {
                (distance(carrier.at, carried.at) > BREAK).then_some(Ended::Far)
            }
        }
    }

    /// The carries kept, as `(carrier, carried)`.
    pub(crate) fn pairs(&self) -> Vec<(u64, u64)> {
        self.by_carried
            .values()
            .map(|carry| (carry.carrier.id, carry.carried.id))
            .collect()
    }

    /// The players carried in the carries resource `resource` started.
    pub(crate) fn of_resource(&self, resource: &str) -> Vec<u64> {
        self.by_carried
            .values()
            .filter(|carry| carry.resource == resource)
            .map(|carry| carry.carried.id)
            .collect()
    }

    /// What every game is told: the whole list.
    pub(crate) fn order(&self) -> Order {
        Order::Carries(Told {
            pairs: self.pairs(),
        })
    }

    /// What a game whose push stream opens is told: the list, none while it is empty.
    pub(crate) fn opening(&self) -> Option<Order> {
        (!self.is_empty()).then(|| self.order())
    }
}
