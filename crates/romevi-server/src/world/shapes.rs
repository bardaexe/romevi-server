// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The build and size resources set for players (`player:SetShape`): kept with the resource
//! that set it, told to every game when one changes ([`Order::PlayerShapes`]), and all of them
//! to a game whose push stream opens. Each game puts a player's shape on their character there.
//!
//! A shape goes when it is cleared, when its resource stops and when its player leaves; every
//! game is told then, so its copy of the player gets their character's own build back.

use std::collections::BTreeMap;

use romevi_session::shape::{PlayerShapes, Shape, ShapeError};
use romevi_session::{Order, PlayerId};

/// The most players one order carries: a full shape (64 controls) is under 2 KB of text, so an
/// order stays under a packet's limit.
pub(crate) const SHAPES_PER_ORDER: usize = 32;

/// A shape a resource set for a player.
#[derive(Clone, Debug, PartialEq)]
struct Kept {
    shape: Shape,
    resource: String,
}

/// Every player's shape a resource set, and the players who left since the games were told.
#[derive(Debug, Default)]
pub(crate) struct Shapes {
    kept: BTreeMap<PlayerId, Kept>,
    left: Vec<PlayerId>,
}

/// The order for `shapes`: each `(player, shape)`, the empty shape for one that has none.
fn order(shapes: Vec<(u64, Shape)>) -> Order {
    Order::PlayerShapes(PlayerShapes { players: shapes })
}

impl Shapes {
    /// Player `id`'s shape, none when no resource set one.
    pub(crate) fn get(&self, id: PlayerId) -> Option<&Shape> {
        self.kept.get(&id).map(|kept| &kept.shape)
    }

    /// `resource` sets player `id`'s shape (empty: their character's own again, whichever
    /// resource set it): what every game is told, none when nothing changed.
    pub(crate) fn set(
        &mut self,
        id: PlayerId,
        resource: &str,
        shape: Shape,
    ) -> Result<Option<Order>, ShapeError> {
        shape.check()?;
        if shape.is_empty() {
            return Ok(self
                .kept
                .remove(&id)
                .map(|_| order(vec![(id.get(), Shape::default())])));
        }
        if self.get(id) == Some(&shape) {
            return Ok(None);
        }
        let told = order(vec![(id.get(), shape.clone())]);
        let resource = resource.to_owned();
        self.kept.insert(id, Kept { shape, resource });
        Ok(Some(told))
    }

    /// Resource `name` stopped: the shapes it set go, what every game is told (none when it
    /// set none).
    pub(crate) fn stopped(&mut self, name: &str) -> Option<Order> {
        let freed: Vec<PlayerId> = self
            .kept
            .iter()
            .filter(|(_, kept)| kept.resource == name)
            .map(|(id, _)| *id)
            .collect();
        for id in &freed {
            self.kept.remove(id);
        }
        let told: Vec<(u64, Shape)> = freed
            .iter()
            .map(|id| (id.get(), Shape::default()))
            .collect();
        (!told.is_empty()).then(|| order(told))
    }

    /// Player `id` left: their shape is forgotten, and the games hear it with [`Shapes::left`].
    pub(crate) fn forget(&mut self, id: PlayerId) {
        if self.kept.remove(&id).is_some() {
            self.left.push(id);
        }
    }

    /// What every game is told of the players who left with a shape since the last call.
    pub(crate) fn left(&mut self) -> Option<Order> {
        let told: Vec<(u64, Shape)> = std::mem::take(&mut self.left)
            .into_iter()
            .map(|id| (id.get(), Shape::default()))
            .collect();
        (!told.is_empty()).then(|| order(told))
    }

    /// Every shape, for a game whose push stream opened: as few orders as fit.
    pub(crate) fn everyone(&self) -> Vec<Order> {
        let all: Vec<(u64, Shape)> = self
            .kept
            .iter()
            .map(|(id, kept)| (id.get(), kept.shape.clone()))
            .collect();
        all.chunks(SHAPES_PER_ORDER)
            .map(|chunk| order(chunk.to_vec()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(controls: &[(&str, f32)], size: Option<f32>) -> Shape {
        Shape {
            controls: controls
                .iter()
                .map(|(k, v)| ((*k).to_owned(), *v))
                .collect(),
            size,
        }
    }

    fn told(order: Option<Order>) -> Vec<(u64, Shape)> {
        match order {
            Some(Order::PlayerShapes(told)) => told.players,
            other => panic!("not a shapes order: {other:?}"),
        }
    }

    #[test]
    fn a_shape_is_told_once_and_cleared_by_any_resource() {
        let mut shapes = Shapes::default();
        let (anna, ben) = (PlayerId::new(3), PlayerId::new(4));
        let strong = shape(&[("biceps", 0.6)], Some(1.05));
        assert_eq!(
            told(shapes.set(anna, "gym", strong.clone()).unwrap()),
            [(3, strong.clone())]
        );
        assert_eq!(shapes.set(anna, "gym", strong.clone()), Ok(None));
        assert_eq!(shapes.get(anna), Some(&strong));
        assert_eq!(shapes.set(ben, "gym", Shape::default()), Ok(None));
        assert_eq!(
            told(shapes.set(anna, "admin", Shape::default()).unwrap()),
            [(3, Shape::default())]
        );
        assert_eq!(shapes.get(anna), None);
    }

    #[test]
    fn a_shape_that_does_not_check_is_refused_and_nothing_changes() {
        let mut shapes = Shapes::default();
        let anna = PlayerId::new(3);
        assert!(
            shapes
                .set(anna, "gym", shape(&[("nose", 0.1)], None))
                .is_err()
        );
        assert!(shapes.set(anna, "gym", shape(&[], Some(3.0))).is_err());
        assert_eq!(shapes.get(anna), None);
        assert!(shapes.everyone().is_empty());
    }

    #[test]
    fn a_stopped_resource_and_a_player_who_left_take_their_shapes_along() {
        let mut shapes = Shapes::default();
        let (anna, ben, cleo) = (PlayerId::new(3), PlayerId::new(4), PlayerId::new(5));
        shapes
            .set(anna, "gym", shape(&[("biceps", 0.6)], None))
            .unwrap();
        shapes.set(ben, "tailor", shape(&[], Some(0.95))).unwrap();
        shapes
            .set(cleo, "gym", shape(&[("belly_fat", 1.0)], None))
            .unwrap();
        assert_eq!(
            told(shapes.stopped("gym")),
            [(3, Shape::default()), (5, Shape::default())]
        );
        assert_eq!(shapes.stopped("gym"), None);
        shapes.forget(ben);
        shapes.forget(anna);
        assert_eq!(told(shapes.left()), [(4, Shape::default())]);
        assert_eq!(shapes.left(), None);
        assert!(shapes.everyone().is_empty());
    }

    #[test]
    fn everyone_is_told_in_orders_that_fit() {
        let mut shapes = Shapes::default();
        let players = SHAPES_PER_ORDER as u64 + 1;
        for id in 1..=players {
            shapes
                .set(PlayerId::new(id), "gym", shape(&[("biceps", 0.1)], None))
                .unwrap();
        }
        let orders = shapes.everyone();
        assert_eq!(orders.len(), 2);
        let all: usize = orders
            .into_iter()
            .map(|order| told(Some(order)).len())
            .sum();
        assert_eq!(all, players as usize);
    }
}
