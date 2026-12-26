// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where the players are, for voice: a picture that every speaker's frames are routed by, so
//! that a frame of speech neither takes the world's lock nor looks at everyone.
//!
//! The picture is made anew as soon as somebody joined, left, came back on another connection,
//! got into free roam or changed routing bucket, and otherwise once it is [`PICTURE_AGE`] old:
//! how far somebody walked in that time does not matter to who hears whom. What players and
//! resources decide about voice (who is muted, channels, who may be recorded) is **not** in it:
//! that is read for every frame.
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use super::relay::Presence;
use crate::app::Lobby;

/// How old the picture gets while nothing but steps changed.
const PICTURE_AGE: Duration = Duration::from_millis(100);
/// The picture's squares, in metres: as wide as the loudest voice carries, so whoever hears a
/// speaker is in theirs or one beside it.
const SQUARE: f32 = 100.0;

/// The picture, and what says that it is outdated.
pub(crate) struct Whereabouts {
    /// The world's `whereabouts`, read without its lock.
    changes: Arc<AtomicU64>,
    picture: Mutex<Option<Arc<Picture>>>,
}

/// Everyone who holds a seat, at one moment.
pub(super) struct Picture {
    made: Instant,
    /// The world's `whereabouts` it was made at.
    at: u64,
    /// In the order of their ids.
    seated: Vec<Seated>,
    /// Who stands in each square, by their place in `seated`.
    squares: HashMap<(i32, i32), Vec<usize>>,
}

/// One player in the picture.
pub(super) struct Seated {
    pub(super) id: u64,
    /// The number of the connection that holds the seat.
    pub(super) connection: u64,
    /// Where voice can place them: in the current world, with a position the server accepted.
    pub(super) presence: Option<Presence>,
    /// The launcher's lease the seat was taken with, and the profile it must be for.
    pub(super) lease: (Option<String>, Option<u64>),
}

fn square(position: [f32; 3]) -> (i32, i32) {
    let along = |metres: f32| (metres / SQUARE).floor() as i32;
    (along(position[0]), along(position[1]))
}

impl Whereabouts {
    pub(crate) fn of(lobby: &Lobby) -> Self {
        Self {
            changes: Arc::clone(&lobby.whereabouts),
            picture: Mutex::default(),
        }
    }

    /// The picture as good as at `now`, made from the world (`look` takes its lock) only when
    /// the one there is outdated, or with `anew` when it is not of this very moment. While one
    /// thread makes it the others wait for that one instead of each making their own.
    pub(super) fn picture(
        &self,
        (now, anew): (Instant, bool),
        look: impl FnOnce(&mut dyn FnMut(&Lobby)),
    ) -> Arc<Picture> {
        let mut kept = self.picture.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(picture) = kept.as_ref() {
            let age = now.saturating_duration_since(picture.made);
            let same = picture.at == self.changes.load(Ordering::Acquire);
            let oldest = if anew { Duration::ZERO } else { PICTURE_AGE };
            if same && age <= oldest {
                return Arc::clone(picture);
            }
        }
        let mut made = None;
        look(&mut |lobby| made = Some(Picture::of(lobby, now)));
        let picture = Arc::new(made.unwrap_or_else(|| Picture::empty(now)));
        *kept = Some(Arc::clone(&picture));
        picture
    }
}

impl Picture {
    fn empty(now: Instant) -> Self {
        Self {
            made: now,
            at: u64::MAX,
            seated: Vec::new(),
            squares: HashMap::new(),
        }
    }

    fn of(lobby: &Lobby, now: Instant) -> Self {
        let world = lobby.world_epoch;
        let held = lobby.seats.iter().filter(|(_, seat)| seat.left.is_none());
        let seated: Vec<Seated> = held
            .map(|(id, seat)| {
                let position = (seat.loaded == Some(world))
                    .then(|| lobby.pose(*id))
                    .flatten()
                    .map(romevi_session::Transform::position);
                Seated {
                    id: id.get(),
                    connection: seat.connection,
                    presence: position.map(|position| Presence {
                        id: id.get(),
                        position,
                        world,
                        bucket: lobby.entities.routing.bucket_of(*id),
                    }),
                    lease: (seat.link.launcher.clone(), seat.profile),
                }
            })
            .collect();
        let mut squares: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (index, one) in seated.iter().enumerate() {
            if let Some(presence) = &one.presence {
                let square = square(presence.position);
                squares.entry(square).or_default().push(index);
            }
        }
        Self {
            made: now,
            // Read under the world's lock, as it is raised.
            at: lobby.whereabouts.load(Ordering::Acquire),
            seated,
            squares,
        }
    }

    /// The world's count of changes it was made at.
    pub(super) fn at(&self) -> u64 {
        self.at
    }

    /// Player `id`, while they hold a seat.
    pub(super) fn seated(&self, id: u64) -> Option<&Seated> {
        let index = self.seated.binary_search_by_key(&id, |one| one.id).ok()?;
        self.seated.get(index)
    }

    /// Everyone voice can place, in the order of their ids.
    pub(super) fn placed(&self) -> Vec<Presence> {
        self.seated.iter().filter_map(|one| one.presence).collect()
    }

    /// Everyone who may hear a voice from `position` near them, and those of `others` who can
    /// be placed, in the order of their ids, each once.
    pub(super) fn around(
        &self,
        position: [f32; 3],
        others: impl IntoIterator<Item = u64>,
    ) -> Vec<Presence> {
        let (x, y) = square(position);
        let squares = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (dx, dy)));
        let mut found: Vec<Presence> = squares
            .filter_map(|(dx, dy)| {
                let at = (x.saturating_add(dx), y.saturating_add(dy));
                self.squares.get(&at)
            })
            .flatten()
            .filter_map(|index| self.seated[*index].presence)
            .collect();
        let others = others.into_iter();
        found.extend(others.filter_map(|id| self.seated(id)?.presence));
        found.sort_unstable_by_key(|presence| presence.id);
        found.dedup_by_key(|presence| presence.id);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Seat, SeatLink};
    use romevi_session::{Motion, Player, PlayerId, Transform};

    /// A lobby of players 1, 2, ... in free roam at these places along the first axis.
    fn lobby(places: &[f32]) -> Lobby {
        let mut lobby = Lobby::new();
        for (index, x) in places.iter().enumerate() {
            let id = PlayerId::new(index as u64 + 1);
            let transform = Some(Transform::new([*x, 0.0, 0.0], 0.0).unwrap());
            let motion = Some(Motion {
                sequence: 1,
                transform,
            });
            let name = format!("p{index}");
            lobby.players.insert(id, Player { id, name, motion });
            let link = SeatLink::new(String::new(), None);
            let mut seat = Seat::new(link, id.get() * 10, Instant::now());
            seat.loaded = Some(lobby.world_epoch);
            lobby.seats.insert(id, seat);
        }
        lobby
    }

    fn ids(found: &[Presence]) -> Vec<u64> {
        found.iter().map(|presence| presence.id).collect()
    }

    #[test]
    fn whoever_may_hear_a_voice_is_around_and_the_far_only_when_asked_for() {
        // Across the edges of the squares, and on both sides of the origin.
        let places = [0.0, 99.0, 100.0, -99.5, 250.0, -201.0, 9_000.0];
        let picture = Picture::of(&lobby(&places), Instant::now());
        assert_eq!(ids(&picture.around([0.0; 3], [])), [1, 2, 3, 4]);
        // Everyone within a voice's reach of any place is among those around it.
        for x in (-400..400).step_by(7) {
            let around = ids(&picture.around([x as f32, 0.0, 0.0], []));
            for (index, place) in places.iter().enumerate() {
                let near = (place - x as f32).abs() <= *crate::config::VOICE_RADIUS.end();
                assert!(!near || around.contains(&(index as u64 + 1)), "{x}");
            }
        }
        // Those on a channel, wherever they are; one twice or gone is no trouble.
        assert_eq!(ids(&picture.around([0.0; 3], [7, 2, 99])), [1, 2, 3, 4, 7]);
        assert_eq!(picture.seated(3).unwrap().connection, 30);
        assert!(picture.seated(8).is_none());
    }

    #[test]
    fn the_picture_is_made_again_when_someone_came_or_after_its_time_and_not_before() {
        let mut lobby = lobby(&[0.0, 5.0]);
        let whereabouts = Whereabouts::of(&lobby);
        let start = Instant::now();
        let mut made = 0;
        let mut look = |lobby: &Lobby, now: Instant, anew: bool| {
            let before = made;
            let picture = whereabouts.picture((now, anew), |see| {
                made += 1;
                see(lobby);
            });
            (made - before, picture.seated.len())
        };
        assert_eq!(look(&lobby, start, false), (1, 2));
        // Steps alone, for a while.
        lobby.pose_changed();
        assert_eq!(look(&lobby, start + PICTURE_AGE, false), (0, 2));
        let later = start + PICTURE_AGE + Duration::from_millis(1);
        assert_eq!(look(&lobby, later, false), (1, 2));
        // Someone left: at once.
        lobby.remove(PlayerId::new(2));
        assert_eq!(look(&lobby, later, false), (1, 1));
        assert_eq!(look(&lobby, later, true), (0, 1), "it is of this moment");
        let next = later + Duration::from_millis(1);
        assert_eq!(look(&lobby, next, true), (1, 1), "asked for anew");
    }
}
