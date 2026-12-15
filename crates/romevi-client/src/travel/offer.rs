//! Which prompt is up, and what the one button does with it.
//!
//! The prompt comes up when the player steps onto a spot facing its way, and stays while they
//! do; stepping off or turning away lets it linger [`LINGER`], then it goes. Loading in, entering
//! the world or arriving from a trip on a spot offers nothing until the player leaves it and
//! comes back. A stair door asks at most once every [`STAIR_WAIT`] per place, so a stairwell asks
//! once.
//!
//! One button, the game's interact: a tap (released before [`TAP`]) shows the next choice, a
//! hold of [`HOLD`] travels to the one shown. A button already down when the prompt appears
//! counts only once it was let go. For [`FIGHT`] after the player lost health, shot or fought
//! hand to hand, the prompt says so and does not travel.
//!
//! Pure: the times are passed in.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::places::{self, Choice, Exit, Side, Where};

/// How long a prompt stays after the player stepped off or turned away.
pub(crate) const LINGER: Duration = Duration::from_millis(500);
/// How long a place's stair doors stay quiet after one of its ways out asked.
pub(crate) const STAIR_WAIT: Duration = Duration::from_secs(30);
/// A press let go sooner than this is a tap.
pub(crate) const TAP: Duration = Duration::from_millis(350);
/// A press held this long travels.
pub(crate) const HOLD: Duration = Duration::from_millis(600);
/// How long after a fight travel is refused.
pub(crate) const FIGHT: Duration = Duration::from_secs(10);
/// What the prompt says while travel is refused for a fight.
pub(crate) const NOT_DURING_A_FIGHT: &str = "Not during a fight";

/// Why no prompt may show now, if one may not: the game's state this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Conditions {
    pub in_world: bool,
    pub ped: bool,
    pub in_vehicle: bool,
    pub dead: bool,
    pub loading: bool,
    /// The game's own menu, map or weapon wheel.
    pub menu: bool,
    /// A page has the keyboard or mouse.
    pub page: bool,
    pub trip: bool,
}

impl Conditions {
    /// Why no prompt may show, or `None` when one may.
    pub(crate) fn refused(&self) -> Option<&'static str> {
        [
            (!self.in_world, "not in the server's world"),
            (!self.ped, "no ped"),
            (self.trip, "a trip is running"),
            (self.in_vehicle, "in a vehicle"),
            (self.dead, "dead or dying"),
            (self.loading, "a loading screen is up"),
            (self.menu, "the game's menu, map or weapon wheel is open"),
            (self.page, "a page has the keyboard or mouse"),
        ]
        .into_iter()
        .find_map(|(refused, why)| refused.then_some(why))
    }
}

/// One frame, as the prompt sees it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sense {
    pub now: Instant,
    pub in_world: bool,
    /// The spot the player stands on, facing its way.
    pub standing: Option<Where>,
    /// Why no prompt may show ([`Conditions::refused`]).
    pub refused: Option<&'static str>,
    /// The player's health, when there is a ped.
    pub health: Option<i64>,
    /// Shooting or in a fight hand to hand.
    pub fighting: bool,
    /// The interact button is down.
    pub held: bool,
}

/// A trip to make: from the spot, to the choice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Go {
    pub from: Where,
    pub choice: Choice,
}

/// What the prompt shows, for the page.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct View {
    pub place: &'static str,
    pub choices: Vec<&'static str>,
    pub chosen: usize,
    pub holding: bool,
    pub blocked: Option<&'static str>,
}

#[derive(Debug)]
struct Shown {
    at: Where,
    choices: Vec<Choice>,
    chosen: usize,
    /// When it goes unless the player is still on the spot.
    until: Instant,
}

/// What the button did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    Tap,
    Held,
}

#[derive(Debug, Default)]
struct Button {
    /// When the press began.
    since: Option<Instant>,
    /// The hold fired for this press.
    fired: bool,
    /// Down since before the prompt (or since the last hold): counts once let go.
    release: bool,
}

impl Button {
    /// No prompt: a press now must be let go before it counts.
    fn idle(&mut self, held: bool) {
        *self = Self {
            release: held,
            ..Self::default()
        };
    }

    fn press(&mut self, now: Instant, held: bool) -> Option<Press> {
        if self.release {
            self.release = held;
            return None;
        }
        if held {
            let since = *self.since.get_or_insert(now);
            if !self.fired && now.saturating_duration_since(since) >= HOLD {
                self.fired = true;
                return Some(Press::Held);
            }
            return None;
        }
        let tapped = self
            .since
            .take()
            .is_some_and(|since| !self.fired && now.saturating_duration_since(since) < TAP);
        self.fired = false;
        tapped.then_some(Press::Tap)
    }

    fn holding(&self) -> bool {
        self.since.is_some() && !self.fired && !self.release
    }
}

/// The prompt's state, from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct Offer {
    /// Where the player stood last frame is known (else this frame only learns it).
    primed: bool,
    /// The place and side the player stood on last frame, facing it.
    was: Option<(usize, Side)>,
    shown: Option<Shown>,
    /// When each place's ways out last asked.
    asked_out: BTreeMap<usize, Instant>,
    /// Travel is refused until then.
    fight_until: Option<Instant>,
    health: Option<i64>,
    button: Button,
}

impl Offer {
    /// The player arrived from a trip: the spot they stand on counts as already on it.
    pub(crate) fn arrived(&mut self) {
        self.primed = false;
        self.shown = None;
    }

    /// Whether a prompt is up.
    pub(crate) fn showing(&self) -> bool {
        self.shown.is_some()
    }

    fn blocked(&self, now: Instant) -> Option<&'static str> {
        self.fight_until
            .is_some_and(|until| now < until)
            .then_some(NOT_DURING_A_FIGHT)
    }

    /// One frame; a trip to make, if the button asked for one.
    pub(crate) fn step(&mut self, sense: &Sense) -> Option<Go> {
        let now = sense.now;
        let hurt =
            matches!((self.health, sense.health), (Some(before), Some(health)) if health < before);
        if hurt || sense.fighting {
            self.fight_until = Some(now + FIGHT);
        }
        self.health = sense.health;
        if !sense.in_world {
            // Entering the world on a spot offers nothing.
            self.primed = false;
            self.shown = None;
            self.button.idle(sense.held);
            return None;
        }
        let side = sense.standing.map(|at| (at.place, at.side));
        if !self.primed {
            self.primed = true;
            self.was = side;
            self.shown = None;
            self.button.idle(sense.held);
            return None;
        }
        let fresh = side.is_some() && side != self.was;
        self.was = side;
        if sense.refused.is_some() {
            self.shown = None;
            self.button.idle(sense.held);
            return None;
        }
        if let Some(at) = sense.standing {
            let choices = places::choices(at);
            let ask = fresh && !choices.is_empty() && self.may_ask(at, now);
            match &mut self.shown {
                // On a spot like the one that put it up: it stays.
                Some(shown)
                    if (shown.at.place, shown.at.side) == (at.place, at.side)
                        && shown.choices == choices =>
                {
                    shown.at = at;
                    shown.until = now + LINGER;
                }
                _ if ask => {
                    if at.side == Side::Exit {
                        self.asked_out.insert(at.place, now);
                    }
                    self.shown = Some(Shown {
                        at,
                        choices,
                        chosen: 0,
                        until: now + LINGER,
                    });
                    self.button.idle(sense.held);
                    return None;
                }
                _ => {}
            }
        }
        if self.shown.as_ref().is_some_and(|shown| now >= shown.until) {
            self.shown = None;
        }
        let blocked = self.blocked(now).is_some();
        let Some(shown) = &mut self.shown else {
            self.button.idle(sense.held);
            return None;
        };
        match self.button.press(now, sense.held) {
            Some(Press::Tap) => {
                shown.chosen = (shown.chosen + 1) % shown.choices.len();
                None
            }
            Some(Press::Held) if !blocked => {
                let go = Go {
                    from: shown.at,
                    choice: shown.choices[shown.chosen],
                };
                self.shown = None;
                // The button is still down: it counts again once let go.
                self.button.idle(true);
                Some(go)
            }
            _ => None,
        }
    }

    /// A stair door asks at most once every [`STAIR_WAIT`] per place.
    fn may_ask(&self, at: Where, now: Instant) -> bool {
        places::kind(at) != Some(Exit::Stairs)
            || self
                .asked_out
                .get(&at.place)
                .is_none_or(|asked| now.saturating_duration_since(*asked) >= STAIR_WAIT)
    }

    /// What the prompt shows now, if it is up.
    pub(crate) fn view(&self, now: Instant) -> Option<View> {
        let shown = self.shown.as_ref()?;
        let place = places::PLACES.get(shown.at.place)?;
        let blocked = self.blocked(now);
        Some(View {
            place: place.name,
            choices: shown.choices.iter().map(|choice| choice.label).collect(),
            chosen: shown.chosen,
            holding: blocked.is_none() && self.button.holding(),
            blocked,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::travel::places::{PLACES, Spot, turned};

    /// A player walking about: the frame's time, where they stand, the button.
    struct Walk {
        offer: Offer,
        start: Instant,
        ms: u64,
        health: i64,
    }

    fn place(name: &str) -> usize {
        PLACES.iter().position(|place| place.name == name).unwrap()
    }

    fn spot(at: Where) -> Spot {
        *places::spot_of(at).unwrap().1
    }

    const NOWHERE: ([f32; 3], f32) = ([0.0, 0.0, 0.0], 0.0);

    fn on(at: Where) -> ([f32; 3], f32) {
        let spot = spot(at);
        (spot.at, spot.heading)
    }

    impl Walk {
        fn new() -> Self {
            Self {
                offer: Offer::default(),
                start: Instant::now(),
                ms: 0,
                health: 200,
            }
        }

        fn now(&self) -> Instant {
            self.start + Duration::from_millis(self.ms)
        }

        fn frame(&mut self, ms: u64, pose: ([f32; 3], f32), held: bool) -> Option<Go> {
            self.frame_with(ms, pose, held, None, false)
        }

        fn frame_with(
            &mut self,
            ms: u64,
            pose: ([f32; 3], f32),
            held: bool,
            refused: Option<&'static str>,
            fighting: bool,
        ) -> Option<Go> {
            self.ms = ms;
            self.offer.step(&Sense {
                now: self.now(),
                in_world: true,
                standing: places::standing(pose.0, pose.1),
                refused,
                health: Some(self.health),
                fighting,
                held,
            })
        }

        fn view(&self) -> Option<View> {
            self.offer.view(self.now())
        }
    }

    fn bayside_door() -> Where {
        Where {
            place: place("Bayside Apartments"),
            side: Side::Exit,
            index: 0,
        }
    }

    fn bayside_entrance() -> Where {
        Where {
            place: place("Bayside Apartments"),
            side: Side::Entrance,
            index: 0,
        }
    }

    /// Primed away from every spot, then on `at`: the prompt is up.
    fn shown_at(at: Where) -> Walk {
        let mut walk = Walk::new();
        walk.frame(0, NOWHERE, false);
        walk.frame(16, on(at), false);
        assert!(walk.offer.showing());
        walk
    }

    #[test]
    fn stepping_on_facing_in_shows_the_prompt_and_facing_away_does_not() {
        let mut walk = Walk::new();
        walk.frame(0, NOWHERE, false);
        let (at, heading) = on(bayside_entrance());
        walk.frame(16, (at, turned(heading)), false);
        assert!(!walk.offer.showing());
        walk.frame(32, NOWHERE, false);
        walk.frame(48, (at, heading), false);
        let view = walk.view().unwrap();
        assert_eq!(view.place, "Bayside Apartments");
        assert_eq!(view.choices, ["Room"]);
        assert_eq!((view.chosen, view.holding, view.blocked), (0, false, None));
    }

    #[test]
    fn the_prompt_stays_while_on_the_spot_and_lingers_half_a_second_after() {
        let mut walk = shown_at(bayside_door());
        for ms in (32..3000).step_by(16) {
            walk.frame(ms, on(bayside_door()), false);
            assert!(walk.offer.showing(), "{ms}");
        }
        // Turning away: still there for the linger, then gone.
        let (at, heading) = on(bayside_door());
        walk.frame(3000, (at, turned(heading)), false);
        assert!(walk.offer.showing());
        walk.frame(3400, (at, turned(heading)), false);
        assert!(walk.offer.showing());
        walk.frame(3600, (at, turned(heading)), false);
        assert!(!walk.offer.showing());
        // Facing in again on the same spot: a new prompt.
        walk.frame(3700, on(bayside_door()), false);
        assert!(walk.offer.showing());
    }

    #[test]
    fn loading_in_on_a_spot_offers_nothing_until_the_player_comes_back() {
        let mut walk = Walk::new();
        walk.frame(0, on(bayside_door()), false);
        walk.frame(16, on(bayside_door()), false);
        assert!(!walk.offer.showing());
        walk.frame(32, NOWHERE, false);
        walk.frame(48, on(bayside_door()), false);
        assert!(walk.offer.showing());
        // Arriving from a trip: the same.
        walk.offer.arrived();
        walk.frame(64, on(bayside_entrance()), false);
        walk.frame(80, on(bayside_entrance()), false);
        assert!(!walk.offer.showing());
        // Leaving the world and entering it again on a spot: the same.
        walk.frame(96, NOWHERE, false);
        walk.ms = 112;
        walk.offer.step(&Sense {
            now: walk.now(),
            in_world: false,
            standing: None,
            refused: Some("not in the server's world"),
            health: None,
            fighting: false,
            held: false,
        });
        walk.frame(128, on(bayside_entrance()), false);
        walk.frame(144, on(bayside_entrance()), false);
        assert!(!walk.offer.showing());
    }

    #[test]
    fn a_stair_door_asks_once_every_thirty_seconds() {
        let pegassi = place("Pegassi Residences");
        let stairs = |index| Where {
            place: pegassi,
            side: Side::Exit,
            index,
        };
        let mut walk = shown_at(stairs(3));
        // Down the stairwell past the next door: nothing.
        walk.frame(5_000, NOWHERE, false);
        walk.frame(10_000, on(stairs(2)), false);
        assert!(!walk.offer.showing());
        walk.frame(15_000, NOWHERE, false);
        walk.frame(20_000, on(stairs(1)), false);
        assert!(!walk.offer.showing());
        // Thirty seconds after the first: asked again.
        walk.frame(29_000, NOWHERE, false);
        walk.frame(30_016, on(stairs(1)), false);
        assert!(walk.offer.showing());
        // Another kind of way out is not held back.
        walk.frame(31_000, NOWHERE, false);
        walk.frame(31_016, on(stairs(0)), false);
        assert!(walk.offer.showing());
    }

    #[test]
    fn a_tap_shows_the_next_choice_and_wraps() {
        let pegassi = place("Pegassi Residences");
        let lift = Where {
            place: pegassi,
            side: Side::Exit,
            index: 6,
        };
        let mut walk = shown_at(lift);
        let mut chosen = Vec::new();
        let mut ms = 100;
        for _ in 0..5 {
            assert_eq!(walk.frame(ms, on(lift), true), None);
            assert!(walk.view().unwrap().holding);
            assert_eq!(walk.frame(ms + 200, on(lift), false), None);
            chosen.push(walk.view().unwrap().chosen);
            ms += 400;
        }
        assert_eq!(chosen, [1, 2, 3, 0, 1]);
        // Let go between a tap and a hold: nothing.
        walk.frame(ms, on(lift), true);
        walk.frame(ms + 400, on(lift), false);
        assert_eq!(walk.view().unwrap().chosen, 1);
    }

    #[test]
    fn a_hold_travels_once_to_the_choice_shown() {
        let door = bayside_door();
        let mut walk = shown_at(door);
        // Tap to the parking lot, then hold.
        walk.frame(100, on(door), true);
        walk.frame(200, on(door), false);
        assert_eq!(walk.frame(300, on(door), true), None);
        assert_eq!(walk.frame(850, on(door), true), None);
        let go = walk.frame(900, on(door), true).unwrap();
        assert_eq!((go.from, go.choice.label), (door, "Parking lot"));
        assert!(!walk.offer.showing());
        // Still held: nothing more.
        for ms in (916..3000).step_by(16) {
            assert_eq!(walk.frame(ms, on(door), true), None);
        }
    }

    #[test]
    fn a_button_down_before_the_prompt_counts_only_once_let_go() {
        let door = bayside_door();
        let mut walk = Walk::new();
        walk.frame(0, NOWHERE, true);
        walk.frame(16, on(door), true);
        assert!(walk.offer.showing());
        for ms in (32..2000).step_by(16) {
            assert_eq!(walk.frame(ms, on(door), true), None);
            assert!(!walk.view().unwrap().holding);
        }
        // Let go (not a tap), then a hold travels.
        walk.frame(2000, on(door), false);
        assert_eq!(walk.view().unwrap().chosen, 0);
        walk.frame(2100, on(door), true);
        assert!(walk.frame(2700, on(door), true).is_some());
    }

    #[test]
    fn no_travel_for_ten_seconds_after_a_fight() {
        let door = bayside_door();
        for fight in ["hurt", "shot", "melee"] {
            let mut walk = shown_at(door);
            match fight {
                "hurt" => {
                    walk.health = 150;
                    walk.frame(100, on(door), false);
                }
                _ => {
                    walk.frame_with(100, on(door), false, None, true);
                }
            }
            assert_eq!(walk.view().unwrap().blocked, Some(NOT_DURING_A_FIGHT));
            // A hold does nothing, and does not fire later while still held.
            walk.frame(200, on(door), true);
            assert!(!walk.view().unwrap().holding);
            for ms in (216..10_200).step_by(16) {
                assert_eq!(walk.frame(ms, on(door), true), None, "{fight} {ms}");
            }
            walk.frame(10_200, on(door), false);
            assert_eq!(walk.view().unwrap().blocked, None);
            walk.frame(10_300, on(door), true);
            assert!(walk.frame(10_900, on(door), true).is_some(), "{fight}");
        }
    }

    #[test]
    fn nothing_shows_while_any_condition_refuses() {
        let ready = Conditions {
            in_world: true,
            ped: true,
            ..Conditions::default()
        };
        assert_eq!(ready.refused(), None);
        let each: [fn(&mut Conditions); 8] = [
            |c| c.in_world = false,
            |c| c.ped = false,
            |c| c.in_vehicle = true,
            |c| c.dead = true,
            |c| c.loading = true,
            |c| c.menu = true,
            |c| c.page = true,
            |c| c.trip = true,
        ];
        for change in each {
            let mut conditions = ready;
            change(&mut conditions);
            let refused = conditions.refused();
            assert!(refused.is_some(), "{conditions:?}");
            // Stepping on while refused: nothing; the prompt up goes at once.
            let door = bayside_door();
            let mut walk = Walk::new();
            walk.frame(0, NOWHERE, false);
            walk.frame_with(16, on(door), false, refused, false);
            assert!(!walk.offer.showing());
            let mut walk = shown_at(door);
            walk.frame_with(32, on(door), false, refused, false);
            assert!(!walk.offer.showing());
            // The hold does not travel either.
            assert_eq!(walk.frame_with(700, on(door), true, refused, false), None);
        }
    }
}
