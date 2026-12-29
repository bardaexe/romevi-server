// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The interactions with a game that is not there: what is made and shown on which button, and
//! which presses are reported.

use super::*;

/// The entity a target with this shared id is in the fake game.
const PERSON: u32 = 7;
const CAR: u32 = 8;
/// The car's box.
const BODY: [[f32; 3]; 2] = [[-1.0, -2.4, -0.5], [1.0, 2.6, 0.9]];

#[derive(Default)]
struct Fake {
    next: i32,
    live: BTreeSet<i32>,
    prompts: BTreeSet<i32>,
    down: BTreeSet<i32>,
    /// How many groups were made in all.
    made: usize,
    groups: BTreeMap<i32, Style>,
    /// Each button's place in its group.
    places: BTreeMap<i32, usize>,
    /// What the shown ones say.
    lines: BTreeMap<i32, Line>,
    titles: Vec<String>,
    /// Where the nearest object of the one model is.
    till: Option<[f32; 3]>,
    /// The person died.
    dead: bool,
    /// Where the player is in the car's frame.
    beside: [f32; 3],
}

fn number(handle: Handle) -> i32 {
    let (Handle::Interaction(id) | Handle::Prompt(id)) = handle;
    id
}

impl Fake {
    /// The words on the buttons shown, by their place.
    fn words(&self) -> Vec<&str> {
        let mut lines: Vec<_> = self.lines.iter().collect();
        lines.sort_by_key(|(button, _)| self.places[*button]);
        lines.iter().map(|(_, line)| line.words.as_str()).collect()
    }

    /// The button that says `words`: its number.
    fn handle_of(&self, words: &str) -> i32 {
        let found = self.lines.iter().find(|(_, line)| line.words == words);
        *found
            .unwrap_or_else(|| panic!("no {words} in {:?}", self.words()))
            .0
    }

    fn styles(&self) -> Vec<Style> {
        self.groups.values().copied().collect()
    }
}

impl Backend for Fake {
    fn locate(&mut self, target: &Target) -> Option<Located> {
        let place = |position| Located {
            position,
            entity: None,
        };
        match *target {
            Target::Position(position) => Some(place(position)),
            Target::Model { .. } => self.till.map(place),
            Target::Entity { id, offset } => Some(Located {
                position: offset,
                entity: Some(u128::from(id)),
            }),
            Target::Player { .. } => None,
        }
    }
    fn person(&mut self, entity: u128) -> bool {
        entity == u128::from(PERSON) && !self.dead
    }
    fn beside(&mut self, entity: u128) -> Option<([[f32; 3]; 2], [f32; 3])> {
        (entity == u128::from(CAR)).then_some((BODY, self.beside))
    }
    fn open(&mut self, style: Style, spot: &Spot) -> Option<Group> {
        self.next += 1;
        self.made += 1;
        self.groups.insert(self.next, style);
        Some(Group {
            style,
            spot: *spot,
            id: self.next,
        })
    }
    fn button(&mut self, group: &Group, button: usize, line: &Line) -> Option<Handle> {
        self.next += 1;
        self.live.insert(self.next);
        self.places.insert(self.next, button);
        self.lines.insert(self.next, line.clone());
        if group.style == Style::Buttons {
            self.prompts.insert(self.next);
            return Some(Handle::Prompt(self.next));
        }
        Some(Handle::Interaction(self.next))
    }
    fn change(&mut self, handle: Handle, line: &Line) -> bool {
        let Handle::Interaction(id) = handle else {
            return false;
        };
        self.lines.insert(id, line.clone());
        true
    }
    fn hide(&mut self, handle: Handle) -> bool {
        self.lines.remove(&number(handle));
        if let Handle::Prompt(id) = handle {
            self.live.remove(&id);
            return false;
        }
        true
    }
    fn title(&mut self, _: &Group, title: &str) -> bool {
        self.titles.push(title.into());
        true
    }
    fn close(&mut self, group: &Group, buttons: &[Handle]) {
        self.groups.remove(&group.id);
        for handle in buttons {
            self.live.remove(&number(*handle));
            self.lines.remove(&number(*handle));
        }
    }
    fn alive(&mut self, _: &Group, buttons: &[Handle]) -> bool {
        buttons.iter().all(|b| self.live.contains(&number(*b)))
    }
    fn down(&mut self, handle: Handle) -> bool {
        self.down.contains(&number(handle))
    }
}

fn item(id: u32, x: f32, hold: u32) -> Interaction {
    Interaction {
        id,
        target: Target::Position([x, 0.0, 0.0]),
        label: "Buy".into(),
        hold,
        radius: 1.5,
        facing: true,
        on_foot: true,
    }
}

fn pressed(id: u32) -> Used {
    Used {
        id,
        at: None,
        option: None,
    }
}

fn at(x: f32) -> Near {
    Near {
        position: Some([x, 0.0, 0.0]),
        in_vehicle: false,
    }
}

#[test]
fn an_interaction_is_made_only_near_its_player() {
    let (mut fake, mut ui, now) = (Fake::default(), Interactions::default(), Instant::now());
    ui.receive(vec![item(1, 0.0, 0), item(2, 20.0, 0)], &[], vec![]);
    ui.step(&mut fake, at(1.0), now, false);
    assert_eq!(ui.made(), 1);
    // Just past the radius: kept (hysteresis); well past: taken away.
    ui.step(&mut fake, at(2.0), now, false);
    assert_eq!(fake.live.len(), 1);
    ui.step(&mut fake, at(5.0), now, false);
    assert!(fake.live.is_empty());
    // In a vehicle: not for one that asks for players on foot.
    ui.step(
        &mut fake,
        Near {
            position: Some([0.0; 3]),
            in_vehicle: true,
        },
        now,
        false,
    );
    assert!(fake.live.is_empty());
    // Taken away by the server.
    ui.step(&mut fake, at(0.0), now, false);
    assert_eq!(fake.live.len(), 1);
    ui.receive(vec![], &[1], vec![]);
    ui.step(&mut fake, at(0.0), now, false);
    assert!(fake.live.is_empty());
}

#[test]
fn a_press_is_reported_once_until_the_button_goes_up() {
    let (mut fake, mut ui, now) = (Fake::default(), Interactions::default(), Instant::now());
    ui.receive(vec![item(1, 0.0, 0)], &[], vec![]);
    assert!(ui.step(&mut fake, at(0.0), now, false).is_empty());
    let handle = *fake.live.iter().next().unwrap();
    fake.down.insert(handle);
    assert_eq!(ui.step(&mut fake, at(0.0), now, false), [pressed(1)]);
    assert!(ui.step(&mut fake, at(0.0), now, false).is_empty());
    fake.down.clear();
    ui.step(&mut fake, at(0.0), now, false);
    fake.down.insert(handle);
    assert_eq!(ui.step(&mut fake, at(0.0), now, false), [pressed(1)]);
}

#[test]
fn a_prompts_hold_is_reported_after_its_time_and_not_when_let_go_early() {
    let (mut fake, mut ui, now) = (Fake::default(), Interactions::default(), Instant::now());
    let mut prompt = item(1, 0.0, 1500);
    prompt.facing = false;
    ui.receive(vec![prompt], &[], vec![]);
    ui.step(&mut fake, at(0.0), now, false);
    let handle = *fake.live.iter().next().unwrap();
    fake.down.insert(handle);
    let ms = |ms| now + Duration::from_millis(ms);
    assert!(ui.step(&mut fake, at(0.0), ms(100), false).is_empty());
    assert!(ui.step(&mut fake, at(0.0), ms(1000), false).is_empty());
    fake.down.clear();
    assert!(ui.step(&mut fake, at(0.0), ms(1200), false).is_empty());
    fake.down.insert(handle);
    assert!(ui.step(&mut fake, at(0.0), ms(1300), false).is_empty());
    assert_eq!(ui.step(&mut fake, at(0.0), ms(2800), false), [pressed(1)]);
}

#[test]
fn one_the_game_lost_is_made_again_and_a_changed_one_says_so_in_place() {
    let (mut fake, mut ui, now) = (Fake::default(), Interactions::default(), Instant::now());
    ui.receive(vec![item(1, 0.0, 0)], &[], vec![]);
    ui.step(&mut fake, at(0.0), now, false);
    fake.live.clear();
    ui.step(&mut fake, at(0.0), now + CHECK_EVERY, false);
    assert_eq!(fake.made, 2);
    assert_eq!(fake.live.len(), 1);
    let mut changed = item(1, 0.0, 0);
    changed.label = "Sell".into();
    ui.receive(vec![changed], &[], vec![]);
    ui.step(&mut fake, at(0.0), now + CHECK_EVERY, false);
    assert_eq!((fake.made, fake.live.len()), (2, 1));
    assert_eq!(fake.words(), ["Sell"]);
}

#[test]
fn the_button_prompt_is_used_when_facing_is_off_or_switched_on() {
    let (mut fake, mut ui, now) = (Fake::default(), Interactions::default(), Instant::now());
    let mut anywhere = item(1, 0.0, 0);
    anywhere.facing = false;
    ui.receive(vec![anywhere, item(2, 0.5, 0)], &[], vec![]);
    ui.step(&mut fake, at(0.0), now, false);
    assert_eq!(fake.prompts.len(), 1);
    ui.clear(&mut fake);
    assert!(fake.live.is_empty());
    ui.receive(vec![item(3, 0.0, 0)], &[], vec![]);
    ui.step(&mut fake, at(0.0), now, true);
    assert_eq!(fake.prompts.len(), 2);
}

#[test]
fn one_on_a_model_follows_the_nearest_object_and_says_which_was_used() {
    let (mut fake, mut ui, now) = (Fake::default(), Interactions::default(), Instant::now());
    let mut till = item(1, 0.0, 0);
    till.target = Target::Model {
        model: 7,
        offset: [0.0; 3],
    };
    assert!(!ui.on_models());
    ui.receive(vec![till], &[], vec![]);
    assert!(ui.on_models());
    // None near: nothing is made.
    ui.step(&mut fake, at(0.0), now, false);
    assert_eq!(fake.made, 0);
    fake.till = Some([1.0, 0.0, 0.0]);
    ui.step(&mut fake, at(0.0), now, false);
    ui.step(&mut fake, at(0.0), now, false);
    assert_eq!(fake.made, 1);
    // Another object is the nearest: made again there, and its place is reported.
    let other = [1.0, 0.5, 0.0];
    fake.till = Some(other);
    ui.step(&mut fake, at(0.0), now, false);
    assert_eq!((fake.made, fake.live.len()), (2, 1));
    fake.down.extend(fake.live.clone());
    let used = Used {
        id: 1,
        at: Some(other),
        option: None,
    };
    assert_eq!(ui.step(&mut fake, at(0.0), now, false), [used]);
    // Gone from the map here.
    fake.till = None;
    ui.step(&mut fake, at(0.0), now, false);
    assert!(fake.live.is_empty());
}

fn offer(key: u32, label: &str) -> Offer {
    Offer {
        key,
        label: label.into(),
        description: String::new(),
        hold: 0,
        radius: 1.5,
        on_foot: true,
        greyed: false,
    }
}

fn six() -> Vec<Offer> {
    let labels = ["One", "Two", "Three", "Four", "Five", "Six"];
    (1..)
        .zip(labels)
        .map(|(key, label)| offer(key, label))
        .collect()
}

/// Interaction `id` on entity `on` with these options, as the server sends it.
fn give(ui: &mut Interactions, (id, on): (u32, u32), options: Vec<Offer>) {
    let mut one = item(id, 0.0, 0);
    one.target = Target::Entity {
        id: on,
        offset: [0.0; 3],
    };
    let offers = Offers {
        of: id,
        title: None,
        options,
    };
    ui.receive(vec![one], &[], vec![offers]);
}

/// A game, its interactions and the time, with `options` on entity `on` shown.
fn showing(on: u32, options: Vec<Offer>) -> (Fake, Interactions, Instant) {
    let (mut fake, mut ui, now) = (Fake::default(), Interactions::default(), Instant::now());
    give(&mut ui, (1, on), options);
    assert!(ui.step(&mut fake, at(0.0), now, false).is_empty());
    (fake, ui, now)
}

/// Press the button that says `words` and let it go: what is reported.
fn tap(fake: &mut Fake, ui: &mut Interactions, words: &str, now: Instant) -> Vec<Used> {
    let button = fake.handle_of(words);
    fake.down.insert(button);
    let used = ui.step(fake, at(0.0), now, false);
    fake.down.clear();
    assert!(ui.step(fake, at(0.0), now, false).is_empty());
    used
}

fn chosen(key: u32) -> Vec<Used> {
    vec![Used {
        id: 1,
        at: None,
        option: Some(key),
    }]
}

#[test]
fn a_person_has_them_in_the_focus_and_a_car_on_its_buttons() {
    let (mut fake, mut ui, now) = showing(PERSON, six()[..3].to_vec());
    assert_eq!(fake.styles(), [Style::Focus]);
    assert_eq!(fake.words(), ["One", "Two", "Three"]);
    assert_eq!(tap(&mut fake, &mut ui, "Two", now), chosen(2));
    // Dead, they are a thing.
    fake.dead = true;
    ui.step(&mut fake, at(0.0), now, false);
    assert_eq!(fake.styles(), [Style::Things]);
    let (fake, ..) = showing(CAR, six()[..3].to_vec());
    assert_eq!(fake.styles(), [Style::Things]);
}

#[test]
fn a_car_has_them_on_the_side_the_player_stands_at() {
    let places = [
        ([-3.0, 0.5, 0.0], [-1.15, 0.1, 0.2]),
        ([1.6, 1.0, 0.0], [1.15, 0.1, 0.2]),
        ([0.4, 5.0, 0.0], [0.0, 2.75, 0.2]),
        ([0.4, -5.0, 0.0], [0.0, -2.55, 0.2]),
    ];
    for (player, wanted) in places {
        let place = side(BODY, player);
        assert!(distance(place, wanted) < 0.001, "{player:?}: {place:?}");
    }
    // They follow the player round it.
    let (mut fake, mut ui, now) = showing(CAR, six()[..3].to_vec());
    let made = fake.made;
    fake.beside = [0.0, 6.0, 0.0];
    ui.step(&mut fake, at(0.0), now, false);
    assert_eq!(fake.made, made, "not while one just looked");
    ui.step(&mut fake, at(0.0), now + CHECK_EVERY, false);
    assert_eq!(fake.made, made + 1);
}

#[test]
fn one_option_is_plain_on_a_thing_and_in_the_focus_on_a_person() {
    let (fake, ..) = showing(CAR, vec![offer(1, "One")]);
    assert_eq!(fake.styles(), [Style::Alone]);
    let (fake, ..) = showing(PERSON, vec![offer(1, "One")]);
    assert_eq!(fake.styles(), [Style::Focus]);
}

#[test]
fn more_than_the_buttons_turn_pages() {
    let (mut fake, mut ui, now) = showing(PERSON, six());
    assert_eq!(fake.words(), ["One", "Two", "Three", MORE]);
    assert!(tap(&mut fake, &mut ui, MORE, now).is_empty());
    assert_eq!(fake.words(), ["Four", "Five", "Six", MORE]);
    assert_eq!(tap(&mut fake, &mut ui, "Five", now), chosen(5));
    tap(&mut fake, &mut ui, MORE, now);
    assert_eq!(fake.words(), ["One", "Two", "Three", MORE]);
    let (fake, ..) = showing(CAR, six());
    assert_eq!(fake.words(), ["One", "Two", MORE]);
}

#[test]
fn a_button_held_while_its_option_changes_does_not_use_the_new_one() {
    let (mut fake, mut ui, now) = showing(PERSON, six()[..2].to_vec());
    let button = fake.handle_of("Two");
    fake.down.insert(button);
    give(
        &mut ui,
        (1, PERSON),
        vec![offer(1, "One"), offer(3, "Three")],
    );
    assert!(ui.step(&mut fake, at(0.0), now, false).is_empty());
    assert!(ui.step(&mut fake, at(0.0), now, false).is_empty());
    assert_eq!(fake.handle_of("Three"), button);
    fake.down.clear();
    ui.step(&mut fake, at(0.0), now, false);
    assert_eq!(tap(&mut fake, &mut ui, "Three", now), chosen(3));
}

#[test]
fn options_come_and_go_without_the_group_being_made_again() {
    let (mut fake, mut ui, now) = showing(PERSON, six()[..3].to_vec());
    let two = fake.handle_of("Two");
    give(&mut ui, (1, PERSON), vec![offer(2, "Two")]);
    ui.step(&mut fake, at(0.0), now, false);
    assert_eq!(fake.words(), ["Two"]);
    give(&mut ui, (1, PERSON), six()[..3].to_vec());
    ui.step(&mut fake, at(0.0), now, false);
    assert_eq!((fake.handle_of("Two"), fake.made), (two, 1));
    assert_eq!(fake.words().len(), 3);
}

#[test]
fn a_greyed_one_says_why_and_is_not_used() {
    let mut locked = offer(1, "Open");
    (locked.greyed, locked.description) = (true, "You need a key".into());
    let (mut fake, mut ui, now) = showing(CAR, vec![locked]);
    assert_eq!(fake.styles(), [Style::Things]);
    assert_eq!(fake.words(), ["Open (You need a key)"]);
    assert!(tap(&mut fake, &mut ui, "Open (You need a key)", now).is_empty());
    give(&mut ui, (1, CAR), vec![offer(1, "Open")]);
    ui.step(&mut fake, at(0.0), now, false);
    assert_eq!((fake.words(), fake.made), (vec!["Open"], 1));
    assert_eq!(tap(&mut fake, &mut ui, "Open", now), chosen(1));
}

#[test]
fn a_button_that_asked_for_a_hold_is_made_again_for_a_press() {
    let mut held = offer(1, "Rob");
    held.hold = 1500;
    let (mut fake, mut ui, now) = showing(PERSON, vec![held.clone(), offer(2, "Talk")]);
    held.hold = 0;
    give(&mut ui, (1, PERSON), vec![held, offer(2, "Talk")]);
    ui.step(&mut fake, at(0.0), now, false);
    assert_eq!((fake.made, fake.groups.len()), (2, 1));
    assert_eq!(fake.words(), ["Rob", "Talk"]);
}

#[test]
fn two_interactions_on_one_person_share_the_focus() {
    let (mut fake, mut ui, now) = showing(PERSON, vec![offer(1, "One"), offer(2, "Two")]);
    give(&mut ui, (5, PERSON), vec![offer(1, "Arrest")]);
    ui.step(&mut fake, at(0.0), now, false);
    assert_eq!((fake.words().len(), ui.made()), (3, 1));
    let used = tap(&mut fake, &mut ui, "Arrest", now);
    assert_eq!((used[0].id, used[0].option), (5, Some(1)));
    ui.receive(vec![], &[1], vec![]);
    ui.step(&mut fake, at(0.0), now, false);
    assert_eq!(fake.words(), ["Arrest"]);
}

#[test]
fn each_option_has_its_own_reach_and_the_title_is_given_once() {
    let mut far = offer(2, "Far");
    far.radius = 5.0;
    let (mut fake, mut ui, now) = (Fake::default(), Interactions::default(), Instant::now());
    let offers = Offers {
        of: 1,
        title: Some("The counter".into()),
        options: vec![offer(1, "Close"), far],
    };
    ui.receive(vec![item(1, 0.0, 0)], &[], vec![offers]);
    ui.step(&mut fake, at(4.0), now, false);
    assert_eq!(fake.words(), ["Far"]);
    ui.step(&mut fake, at(1.0), now, false);
    assert_eq!(fake.words().len(), 2);
    ui.step(&mut fake, at(1.0), now, false);
    // One and several are two groups in the game: each is named.
    assert_eq!(fake.titles, ["The counter", "The counter"]);
}
