// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Name plates: other players' names drawn over their heads, while the server's `name_plates`
//! game system is on (it is by default).
//!
//! Each frame the nearest [`CANDIDATES`] other players within [`RANGE`] are candidates. Whether
//! the game shows one (on screen, not hidden behind something) is asked of the game for at most
//! [`CHECKS_PER_FRAME`] of them a frame, oldest answer first, and an answer older than
//! [`STALE_AFTER`] does not count. The nearest [`MAX_PLATES`] the game shows get a plate: the point
//! [`ABOVE`] their stand-in's position projected onto the screen, handed to the present
//! (`crate::platform::plates`), which draws the names.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::{PlayerId, Transform};
use serde_json::{Value, json};

use crate::game::{Game, entity, native};
use crate::platform::plates::{Plate, publish};
use crate::world::registry;

/// The game system that turns the plates on and off.
pub(crate) const SYSTEM: &str = "name_plates";
/// The most plates drawn at once.
pub(crate) const MAX_PLATES: usize = 4;
/// The nearest players looked at for a plate.
pub(crate) const CANDIDATES: usize = 8;
/// The most players the game is asked about a frame.
pub(crate) const CHECKS_PER_FRAME: usize = 2;
/// An answer older than this does not count.
pub(crate) const STALE_AFTER: Duration = Duration::from_millis(500);
/// Farther than this, in metres, no plate.
pub(crate) const RANGE: f32 = 50.0;
/// How far over a stand-in's position its plate is, in metres: just over the head.
pub(crate) const ABOVE: f32 = 1.1;
/// How often the names are read again from the server's list of players.
const NAMES_EVERY: Duration = Duration::from_secs(1);

/// What the plates keep between frames.
#[derive(Debug, Default)]
pub(crate) struct Picker {
    /// Per player: whether the game showed them, and when it was asked.
    seen: BTreeMap<PlayerId, (bool, Instant)>,
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

impl Picker {
    /// The players to draw a plate for, nearest first: of `others` (where each is), the nearest
    /// within range of `me`; `shows` asks the game whether it shows one.
    pub(crate) fn pick(
        &mut self,
        me: [f32; 3],
        others: &[(PlayerId, [f32; 3])],
        now: Instant,
        mut shows: impl FnMut(PlayerId) -> bool,
    ) -> Vec<PlayerId> {
        let mut near: Vec<(f32, PlayerId)> = others
            .iter()
            .map(|(id, at)| (distance(me, *at), *id))
            .filter(|(far, _)| *far <= RANGE)
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.truncate(CANDIDATES);
        self.seen
            .retain(|id, _| near.iter().any(|(_, near)| near == id));
        let mut asking: Vec<PlayerId> = near.iter().map(|(_, id)| *id).collect();
        let asked_at = |id: &PlayerId| self.seen.get(id).map(|(_, at)| *at);
        asking.sort_by_key(|id| asked_at(id));
        for id in asking.into_iter().take(CHECKS_PER_FRAME) {
            self.seen.insert(id, (shows(id), now));
        }
        near.into_iter()
            .map(|(_, id)| id)
            .filter(|id| {
                self.seen.get(id).is_some_and(|(shown, at)| {
                    *shown && now.saturating_duration_since(*at) < STALE_AFTER
                })
            })
            .take(MAX_PLATES)
            .collect()
    }
}

/// What the frame keeps: the picker and the names.
#[derive(Default)]
struct State {
    picker: Picker,
    names: BTreeMap<PlayerId, String>,
    names_read: Option<Instant>,
}

static STATE: std::sync::Mutex<Option<State>> = std::sync::Mutex::new(None);

/// Once a frame, after the stand-ins' step: the plates worked out and handed to the present.
/// `shown`: other players are shown now; `reading`: the local player; `others`: where the
/// server has them.
pub(crate) fn tick(
    game: &Game,
    shown: bool,
    reading: Option<&crate::game::local::Reading>,
    others: &[(PlayerId, Transform)],
) {
    let me = reading.map(|reading| reading.position);
    let on = crate::platform::features::current().is_some_and(|f| f.system(SYSTEM));
    let (true, true, Some(me)) = (on, shown, me) else {
        publish(Vec::new());
        return;
    };
    let now = Instant::now();
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = state.get_or_insert_with(State::default);
    if state
        .names_read
        .is_none_or(|at| now.saturating_duration_since(at) >= NAMES_EVERY)
    {
        state.names_read = Some(now);
        if let Some(roster) = crate::platform::session::session().and_then(|s| s.roster()) {
            state.names = roster.players.into_iter().map(|p| (p.id, p.name)).collect();
        }
    }
    let places: Vec<(PlayerId, [f32; 3])> = others
        .iter()
        .map(|(id, transform)| (*id, transform.position()))
        .collect();
    let picked = state.picker.pick(me, &places, now, |id| {
        registry::stand_in(id).is_some_and(|guid| on_screen(game, guid))
    });
    let plates = picked
        .into_iter()
        .filter_map(|id| {
            let name = state.names.get(&id)?.clone();
            let at = project(game, registry::stand_in(id)?)?;
            Some(Plate { name, at })
        })
        .collect();
    publish(plates);
}

/// Whether the game shows stand-in `guid`: on screen and not hidden behind something.
fn on_screen(game: &Game, guid: u128) -> bool {
    if !game.valid(guid) {
        return false;
    }
    let ped = [entity(guid)];
    game.bool(native!("IS_ENTITY_ON_SCREEN"), &ped)
        && !game.bool(native!("IS_ENTITY_OCCLUDED"), &ped)
}

/// The point over stand-in `guid`'s head on the screen, as shares of its width and height.
fn project(game: &Game, guid: u128) -> Option<[f32; 2]> {
    if !game.valid(guid) {
        return None;
    }
    let at = game.vector(native!("GET_ENTITY_COORDS"), &[entity(guid), json!(false)])?;
    let over = json!({"x": at[0], "y": at[1], "z": at[2] + ABOVE});
    let results = game.call(
        native!("GET_SCREEN_COORD_FROM_WORLD_COORD"),
        &[over, Value::Null, Value::Null],
    )?;
    let share = |index: usize| results.get(index)?.as_f64().map(|v| v as f32);
    let on = results.first()?.as_bool()?;
    let (x, y) = (share(1)?, share(2)?);
    let inside = (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y);
    (on && inside).then_some([x, y])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(n: u64) -> PlayerId {
        PlayerId::new(n)
    }

    #[test]
    fn the_nearest_shown_players_get_a_plate_and_the_game_is_asked_a_few_a_frame() {
        let mut picker = Picker::default();
        let start = Instant::now();
        // Ten players a metre apart, one out of range.
        let mut others: Vec<(PlayerId, [f32; 3])> = (1..=10)
            .map(|n| (player(n), [n as f32, 0.0, 0.0]))
            .collect();
        others.push((player(99), [RANGE + 1.0, 0.0, 0.0]));
        let mut asked = Vec::new();
        let frame = |picker: &mut Picker, now, hidden: &[u64], asked: &mut Vec<u64>| {
            picker.pick([0.0; 3], &others, now, |id| {
                asked.push(id.get());
                !hidden.contains(&id.get())
            })
        };
        assert_eq!(
            frame(&mut picker, start, &[], &mut asked),
            [player(1), player(2)]
        );
        assert_eq!(asked, [1, 2]);
        // Four frames on, every candidate was asked once; only the nearest four are drawn.
        for step in 1..4 {
            frame(
                &mut picker,
                start + Duration::from_millis(step),
                &[],
                &mut asked,
            );
        }
        assert_eq!(asked.len(), CANDIDATES);
        assert!(!asked.contains(&99));
        let drawn = frame(
            &mut picker,
            start + Duration::from_millis(5),
            &[2],
            &mut asked,
        );
        assert_eq!(drawn.len(), MAX_PLATES);
        // Player 2 was asked again (the oldest answer) and is hidden now.
        assert!(!drawn.contains(&player(2)));
        // An answer goes stale.
        let late = start + STALE_AFTER * 2;
        let drawn = picker.pick([0.0; 3], &others, late, |_| true);
        assert!(drawn.len() <= CHECKS_PER_FRAME);
    }
}
