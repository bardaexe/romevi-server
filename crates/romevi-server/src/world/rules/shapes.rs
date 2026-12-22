// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' build and size (`player:SetShape`): checked, kept in `World::shapes` and told to
//! every game.

use romevi_session::PlayerId;
use romevi_session::shape::{Shape, ShapeError};

use crate::world::World;
use crate::world::decisions::Decisions;

/// Why a shape was not set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ShapeRefused {
    /// The player has no seat on this server.
    Gone,
    /// What is wrong with the shape.
    Shape(ShapeError),
}

impl<L> World<L> {
    /// `resource` sets player `id`'s build and size (`shape`; empty: their character's own
    /// again); every game is told when it changed. Refused for a player not seated.
    pub(crate) fn set_player_shape(
        &mut self,
        id: PlayerId,
        resource: &str,
        shape: Shape,
    ) -> Result<Decisions, ShapeRefused> {
        if !self.seats.contains_key(&id) {
            return Err(ShapeRefused::Gone);
        }
        let told = self
            .shapes
            .set(id, resource, shape)
            .map_err(ShapeRefused::Shape)?;
        let mut decisions = Decisions::default();
        decisions.everyone.extend(told);
        Ok(decisions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::rules::tests::world;
    use romevi_session::Order;
    use std::time::Instant;

    /// A world with one seated player, and their id.
    fn world_with_player() -> (World<()>, PlayerId) {
        (world(&[(1, [0.0; 3])], Instant::now()), PlayerId::new(1))
    }

    fn strong() -> Shape {
        Shape {
            controls: vec![("biceps".into(), 0.6)],
            size: Some(1.05),
        }
    }

    #[test]
    fn a_seated_player_s_shape_is_told_to_everyone_and_goes_when_they_leave() {
        let (mut world, id) = world_with_player();
        let set = world.set_player_shape(id, "gym", strong()).unwrap();
        assert!(matches!(set.everyone.as_slice(), [Order::PlayerShapes(_)]));
        assert_eq!(world.shapes.get(id), Some(&strong()));
        world.remove(id);
        assert_eq!(world.shapes.get(id), None);
        assert!(world.shapes.left().is_some());
    }

    #[test]
    fn a_shape_for_nobody_or_a_wrong_shape_is_refused() {
        let (mut world, id) = world_with_player();
        assert_eq!(
            world
                .set_player_shape(PlayerId::new(99), "gym", strong())
                .err(),
            Some(ShapeRefused::Gone)
        );
        let wrong = Shape {
            controls: vec![("nose".into(), 0.1)],
            size: None,
        };
        assert!(matches!(
            world.set_player_shape(id, "gym", wrong),
            Err(ShapeRefused::Shape(_))
        ));
    }

    #[test]
    fn a_stopped_resource_gives_the_players_their_own_shape_back() {
        let (mut world, id) = world_with_player();
        world.set_player_shape(id, "gym", strong()).unwrap();
        let stopped = world.resource_stopped("gym");
        assert!(
            stopped
                .everyone
                .iter()
                .any(|order| matches!(order, Order::PlayerShapes(_)))
        );
        assert_eq!(world.shapes.get(id), None);
    }
}
