//! Show other players' hostiles (`ROMEVI_COOP_HOSTILES`) on the title thread.
//!
//! The server sends each member the hostiles of other players' worlds near
//! it, as it chose them; this keeps one stand-in for each, keyed by whose
//! world it is in and that world's number for it, moves it when its report
//! changes and retires it once the server stops sending it. A new model
//! under the same key (the reporting game reused its number) is a new
//! stand-in.

use std::collections::BTreeMap;

use crate::{Hostile, PlayerId, Seen};

use super::{Frame, SessionId};

/// The title's side of showing hostiles. Implementations must leave
/// nothing behind when creation fails, and make removing a stand-in the
/// title already took away harmless.
pub trait Crowd {
    type Extra: Copy;
    type Error;

    fn spawn_extra(
        &mut self,
        owner: PlayerId,
        hostile: &Hostile,
    ) -> Result<Self::Extra, Self::Error>;
    fn move_extra(&mut self, extra: Self::Extra, hostile: &Hostile) -> Result<(), Self::Error>;
    fn remove_extra(&mut self, extra: Self::Extra) -> Result<(), Self::Error>;

    /// False when the title has already taken the stand-in away.
    fn extra_is_alive(&self, _extra: Self::Extra) -> bool {
        true
    }
}

struct Shown<Extra> {
    extra: Extra,
    hostile: Hostile,
}

pub struct Extras<Extra> {
    world: Option<(SessionId, u64)>,
    shown: BTreeMap<(PlayerId, u32), Shown<Extra>>,
}

impl<Extra: Copy> Default for Extras<Extra> {
    fn default() -> Self {
        Self {
            world: None,
            shown: BTreeMap::new(),
        }
    }
}

impl<Extra: Copy> Extras<Extra> {
    /// How many stand-ins are shown.
    pub fn len(&self) -> usize {
        self.shown.len()
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }

    /// Show what `frame` carries. A stand-in that fails to be made is tried
    /// again at the next frame; the first error is returned after the rest
    /// were applied.
    pub fn apply<C: Crowd<Extra = Extra>>(
        &mut self,
        crowd: &mut C,
        frame: &Frame,
    ) -> Result<(), C::Error> {
        let world = (frame.session, frame.snapshot.world_epoch);
        if self.world != Some(world) {
            self.disconnect(crowd)?;
            self.world = Some(world);
        }
        let wanted: BTreeMap<(PlayerId, u32), Hostile> = frame
            .snapshot
            .hostiles
            .iter()
            .filter(|seen| seen.owner != frame.local_player)
            .map(|&Seen { owner, hostile }| ((owner, hostile.id), hostile))
            .collect();
        self.shown
            .retain(|_, shown| crowd.extra_is_alive(shown.extra));
        let mut first_error = None;
        let stale: Vec<(PlayerId, u32)> = self
            .shown
            .iter()
            .filter(|(key, shown)| {
                wanted
                    .get(key)
                    .is_none_or(|hostile| hostile.model != shown.hostile.model)
            })
            .map(|(key, _)| *key)
            .collect();
        for key in stale {
            if let Some(shown) = self.shown.get(&key) {
                match crowd.remove_extra(shown.extra) {
                    Ok(()) => {
                        self.shown.remove(&key);
                    }
                    Err(error) => {
                        first_error.get_or_insert(error);
                    }
                }
            }
        }
        for (key, hostile) in wanted {
            match self.shown.get_mut(&key) {
                Some(shown) => {
                    if shown.hostile != hostile {
                        match crowd.move_extra(shown.extra, &hostile) {
                            Ok(()) => shown.hostile = hostile,
                            Err(error) => {
                                first_error.get_or_insert(error);
                            }
                        }
                    }
                }
                None => match crowd.spawn_extra(key.0, &hostile) {
                    Ok(extra) => {
                        self.shown.insert(key, Shown { extra, hostile });
                    }
                    Err(error) => {
                        first_error.get_or_insert(error);
                    }
                },
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    /// Retire every stand-in: leaving the lobby or the world.
    pub fn disconnect<C: Crowd<Extra = Extra>>(&mut self, crowd: &mut C) -> Result<(), C::Error> {
        let mut removal = Ok(());
        self.shown.retain(|_, shown| {
            if removal.is_err() {
                return true;
            }
            removal = crowd.remove_extra(shown.extra);
            removal.is_err()
        });
        if removal.is_ok() {
            self.world = None;
        }
        removal
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{Player, Snapshot, Transform};

    #[derive(Default)]
    struct Street {
        next: u32,
        alive: BTreeMap<u32, Hostile>,
        moves: usize,
        refuse_spawn: bool,
    }

    impl Crowd for Street {
        type Extra = u32;
        type Error = &'static str;

        fn spawn_extra(&mut self, _: PlayerId, hostile: &Hostile) -> Result<u32, Self::Error> {
            if self.refuse_spawn {
                return Err("no model");
            }
            self.next += 1;
            self.alive.insert(self.next, *hostile);
            Ok(self.next)
        }

        fn move_extra(&mut self, extra: u32, hostile: &Hostile) -> Result<(), Self::Error> {
            self.moves += 1;
            self.alive
                .insert(extra, *hostile)
                .map(|_| ())
                .ok_or("moved a stand-in that is gone")
        }

        fn remove_extra(&mut self, extra: u32) -> Result<(), Self::Error> {
            self.alive.remove(&extra);
            Ok(())
        }

        fn extra_is_alive(&self, extra: u32) -> bool {
            self.alive.contains_key(&extra)
        }
    }

    fn cop(id: u32, model: u64, x: f32) -> Hostile {
        Hostile {
            id,
            model,
            transform: Transform::new([x, 0.0, 0.0], 0.0).expect("pose"),
        }
    }

    fn frame(epoch: u64, hostiles: &[(u64, Hostile)]) -> Frame {
        let player = |id: u64| Player {
            id: PlayerId(id),
            name: format!("p{id}"),
            motion: None,
        };
        Frame {
            session: SessionId(1),
            local_player: PlayerId(1),
            snapshot: Arc::new(Snapshot {
                revision: 1,
                world_epoch: epoch,
                capacity: 4,
                players: vec![player(1), player(2), player(3)],
                hostiles: hostiles
                    .iter()
                    .map(|&(owner, hostile)| Seen {
                        owner: PlayerId(owner),
                        hostile,
                    })
                    .collect(),
                police_by: None,
                wounds: Vec::new(),
                events: Vec::new(),
                packets: 0,
            }),
        }
    }

    #[test]
    fn hostiles_are_shown_moved_and_retired_as_the_server_sends_them() {
        let mut street = Street::default();
        let mut extras = Extras::default();
        extras
            .apply(
                &mut street,
                &frame(1, &[(2, cop(7, 0xc0, 1.0)), (3, cop(7, 0xc0, 2.0))]),
            )
            .unwrap();
        // The same number in two worlds is two people.
        assert_eq!(street.alive.len(), 2);

        extras
            .apply(
                &mut street,
                &frame(1, &[(2, cop(7, 0xc0, 1.0)), (3, cop(7, 0xc0, 5.0))]),
            )
            .unwrap();
        assert_eq!(street.moves, 1);

        // Player 3's cop is no longer sent: retired. Player 2's changed model: made anew.
        extras
            .apply(&mut street, &frame(1, &[(2, cop(7, 0xd0, 1.0))]))
            .unwrap();
        assert_eq!(street.alive.len(), 1);
        assert_eq!(street.alive.values().next().unwrap().model, 0xd0);

        // This player's own hostiles are never shown here.
        extras
            .apply(
                &mut street,
                &frame(1, &[(1, cop(9, 0xc0, 0.0)), (2, cop(7, 0xd0, 1.0))]),
            )
            .unwrap();
        assert_eq!(street.alive.len(), 1);

        // A new world retires all of them first.
        let before: Vec<u32> = street.alive.keys().copied().collect();
        extras
            .apply(&mut street, &frame(2, &[(2, cop(7, 0xd0, 1.0))]))
            .unwrap();
        assert_eq!(street.alive.len(), 1);
        assert_ne!(street.alive.keys().copied().collect::<Vec<_>>(), before);
        extras.disconnect(&mut street).unwrap();
        assert!(street.alive.is_empty() && extras.is_empty());
    }

    #[test]
    fn a_stand_in_the_title_took_or_could_not_make_is_tried_again() {
        let mut street = Street {
            refuse_spawn: true,
            ..Street::default()
        };
        let mut extras = Extras::default();
        let sent = frame(1, &[(2, cop(4, 0xc0, 1.0))]);
        assert_eq!(extras.apply(&mut street, &sent), Err("no model"));
        assert!(extras.is_empty());
        street.refuse_spawn = false;
        extras.apply(&mut street, &sent).unwrap();
        assert_eq!(extras.len(), 1);
        street.alive.clear();
        extras.apply(&mut street, &sent).unwrap();
        assert_eq!((extras.len(), street.alive.len()), (1, 1));
    }
}
