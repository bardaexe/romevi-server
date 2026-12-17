// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The maintenance: players who left, resources that stopped, blips that follow something, and
//! who is inside each marker.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use romevi_session::order::marks::MAX_MOVES;
use romevi_session::order::{BlipMove, MarksClear};
use romevi_session::{Order, PlayerId};

use super::registry::Marks;
use super::{
    Audience, BELOW, EDGE, Fired, MAINTAIN_EVERY, MOVE_EVERY, MOVE_FAR, MOVE_STEP, Marker, Seen,
    Target, View, distance,
};

/// Whether a player at `at` is inside `marker`; `was` whether they were.
fn within(marker: &Marker, at: [f32; 3], was: bool) -> bool {
    let edge = if was { EDGE } else { 0.0 };
    let across =
        ((at[0] - marker.position[0]).powi(2) + (at[1] - marker.position[1]).powi(2)).sqrt();
    across <= marker.radius + edge
        && at[2] >= marker.position[2] - BELOW - edge
        && at[2] <= marker.position[2] + marker.height + edge
}

impl Marks {
    /// `resource` stopped: its blips and markers go, with one `marksClear` to each game that
    /// had some of them, and nobody hears they left its markers.
    pub(crate) fn stopped(&mut self, resource: &str) {
        let blips: BTreeSet<u32> = self.blips_of(resource).into_iter().collect();
        let markers: BTreeSet<u32> = self.markers_of(resource).into_iter().collect();
        if blips.is_empty() && markers.is_empty() {
            return;
        }
        self.blips.retain(|id, _| !blips.contains(id));
        self.markers.retain(|id, _| !markers.contains(id));
        let mut cleared = Vec::new();
        for (player, shown) in &mut self.shown {
            let had = shown.blips.iter().any(|id| blips.contains(id))
                || shown.markers.iter().any(|id| markers.contains(id));
            shown.blips.retain(|id| !blips.contains(id));
            shown.markers.retain(|id| !markers.contains(id));
            if had {
                cleared.push(*player);
            }
        }
        for player in cleared {
            let clear = Order::MarksClear(MarksClear {
                resource: Some(resource.to_owned()),
            });
            self.sends.push((player, clear));
        }
    }

    /// `player` left the server: their game is given nothing more, they leave every audience
    /// and every marker they were in, and the blips that followed them go.
    fn player_left(&mut self, view: &dyn View, player: PlayerId) {
        self.shown.remove(&player);
        self.given.remove(&player);
        let followed: Vec<u32> = self
            .blips
            .iter()
            .filter(|(_, blip)| blip.target == Some(Target::Player(player)))
            .map(|(id, _)| *id)
            .collect();
        for id in followed {
            self.blips.remove(&id);
            self.refresh_blip(view, id, false);
        }
        for blip in self.blips.values_mut() {
            if let Audience::Players(players) = &mut blip.audience {
                players.remove(&player);
            }
        }
        for (id, marker) in &mut self.markers {
            if let Audience::Players(players) = &mut marker.audience {
                players.remove(&player);
            }
            if marker.inside.remove(&player) {
                self.fired.push(Fired {
                    entered: false,
                    marker: *id,
                    player,
                });
            }
        }
    }

    /// Every [`MAINTAIN_EVERY`]: players who left, following blips (their targets gone, their
    /// buckets, where far games are told they are), games in another bucket, and who is inside
    /// each marker.
    pub(crate) fn maintain(&mut self, view: &dyn View, now: Instant) {
        if self
            .maintained
            .is_some_and(|at| now.saturating_duration_since(at) < MAINTAIN_EVERY)
        {
            return;
        }
        self.maintained = Some(now);
        let present: BTreeSet<PlayerId> = view.players().into_iter().collect();
        let gone: BTreeSet<PlayerId> = self
            .known
            .iter()
            .chain(self.shown.keys())
            .filter(|player| !present.contains(player))
            .copied()
            .collect();
        for player in gone {
            self.player_left(view, player);
        }
        self.known = present.clone();
        self.follow(view, now);
        let moved: Vec<PlayerId> = self
            .shown
            .iter()
            .filter(|(player, shown)| {
                view.player(**player)
                    .is_some_and(|seen| seen.bucket != shown.bucket)
            })
            .map(|(player, _)| *player)
            .collect();
        for player in moved {
            self.refresh_player(view, player);
        }
        self.judge(view, &present);
    }

    /// The blips that follow something: gone with their target, seen in its bucket, and where
    /// it is for the games far from it.
    fn follow(&mut self, view: &dyn View, now: Instant) {
        let following: Vec<(u32, Target)> = self
            .blips
            .iter()
            .filter_map(|(id, blip)| blip.target.map(|target| (*id, target)))
            .collect();
        let mut moves: BTreeMap<PlayerId, Vec<(u32, [f32; 3])>> = BTreeMap::new();
        for (id, target) in following {
            let Some((at, _)) = Self::target_at(view, target) else {
                self.blips.remove(&id);
                self.refresh_blip(view, id, false);
                continue;
            };
            if self
                .blips
                .get(&id)
                .is_some_and(|blip| blip.seen_where(view) != blip.seen_in)
            {
                self.refresh_blip(view, id, false);
            }
            let (Some(at), Some(blip)) = (at, self.blips.get_mut(&id)) else {
                continue;
            };
            blip.position = at;
            let due = blip.told.is_none_or(|(told, when)| {
                distance(told, at) > MOVE_STEP && now.saturating_duration_since(when) >= MOVE_EVERY
            });
            if !due {
                continue;
            }
            blip.told = Some((at, now));
            for (player, shown) in &self.shown {
                if !shown.blips.contains(&id) {
                    continue;
                }
                let far = view
                    .player(*player)
                    .and_then(|seen| seen.position)
                    .is_none_or(|position| distance(position, at) > MOVE_FAR);
                if far {
                    moves.entry(*player).or_default().push((id, at));
                }
            }
        }
        for (player, moved) in moves {
            for chunk in moved.chunks(MAX_MOVES) {
                let order = Order::BlipMove(BlipMove {
                    blips: chunk.to_vec(),
                });
                self.sends.push((player, order));
            }
        }
    }

    /// Who is inside each marker that triggers: those who came in entered, those who went out
    /// (or died, or cannot see it any more) left.
    fn judge(&mut self, view: &dyn View, present: &BTreeSet<PlayerId>) {
        let seen: BTreeMap<PlayerId, Seen> = present
            .iter()
            .filter_map(|player| view.player(*player).map(|seen| (*player, seen)))
            .collect();
        for (id, marker) in &mut self.markers {
            if !marker.trigger {
                continue;
            }
            let place = marker.seen_where();
            for (player, state) in &seen {
                let was = marker.inside.contains(player);
                let inside = state.active
                    && marker.audience.has(*player)
                    && place.admits(state.bucket)
                    && state.position.is_some_and(|at| within(marker, at, was));
                if inside != was {
                    if inside {
                        marker.inside.insert(*player);
                    } else {
                        marker.inside.remove(player);
                    }
                    self.fired.push(Fired {
                        entered: inside,
                        marker: *id,
                        player: *player,
                    });
                }
            }
        }
    }
}
