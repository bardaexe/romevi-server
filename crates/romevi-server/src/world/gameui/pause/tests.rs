// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pause menu's entries and pages against a world of their own: no server, no game, no clock
//! but the one passed in.
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use romevi_session::gameui::Closed;
use romevi_session::gameui::pause::{self as wire, RowKind};
use romevi_session::packet::ToClient;

use super::super::view::{EntityView, Nearby, PlayerView, View};
use super::spec::Row;
use super::*;

const SHOP: &str = "shop";
const LIMITS: (usize, usize) = (DEFAULT_LIMIT, DEFAULT_RESOURCE_LIMIT);

/// Players 1 and 2, spawned.
struct Here;

impl View for Here {
    fn player(&self, id: u64) -> Option<PlayerView> {
        (id <= 2).then_some(PlayerView {
            position: None,
            heading: 0.0,
            alive: true,
            spawned: true,
            bucket: 0,
            in_vehicle: false,
        })
    }
    fn entity(&self, _id: u32) -> Option<EntityView> {
        None
    }
    fn near(&self, _at: [f32; 3], _radius: f32, _bucket: u32) -> Vec<Nearby> {
        Vec::new()
    }
    fn players(&self) -> Vec<u64> {
        vec![1, 2]
    }
}

fn row(id: &str, kind: RowKind) -> Row {
    Row {
        id: id.into(),
        kind,
        label: format!("The {id}"),
        value: 1,
        choices: match kind {
            RowKind::Choice => vec!["Red".into(), "Blue".into(), "Black".into()],
            _ => Vec::new(),
        },
        ..Row::default()
    }
}

fn page(rows: Vec<Row>) -> Page {
    Page {
        title: "Garage".into(),
        back: "Back".into(),
        sections: vec![Section {
            title: "My car".into(),
            rows,
        }],
        ..Page::default()
    }
}

/// One row of every kind but `page`.
fn garage() -> Page {
    page(vec![
        row("bring", RowKind::Action),
        row("lock", RowKind::Toggle),
        row("horn", RowKind::Slider),
        row("colour", RowKind::Choice),
        row("owned", RowKind::Text),
    ])
}

fn entry(pages: Vec<u32>) -> Entry {
    Entry {
        resource: SHOP.into(),
        label: "Garage".into(),
        pages,
        enabled: true,
        ..Entry::default()
    }
}

/// The pause menu with players 1 and 2, whose games can do everything, and a clock.
struct Bench {
    pause: Pause,
    now: Instant,
}

impl Bench {
    fn new() -> Self {
        let mut pause = Pause::default();
        for player in [1, 2] {
            pause.supports(
                player,
                wire::Support {
                    pages: true,
                    entries: true,
                    game_entries: true,
                    open: true,
                },
            );
        }
        Self {
            pause,
            now: Instant::now(),
        }
    }

    /// With one page shown to everyone.
    fn showing(shown: Page) -> (Self, u32) {
        let mut bench = Self::new();
        let page = bench.pause.create_page(SHOP, shown, LIMITS).unwrap();
        bench.pause.create_entry(entry(vec![page])).unwrap();
        bench.step();
        (bench, page)
    }

    /// Half a second later, everything due is sent.
    fn step(&mut self) {
        self.now += Duration::from_millis(500);
        self.pause.maintain(&BTreeSet::from([1, 2]), self.now);
    }

    /// What `player`'s game was sent since the last look.
    fn sent(&mut self, player: u64) -> Vec<ToClient> {
        let mut mine = Vec::new();
        for (to, packet) in self.pause.take_out() {
            if to == player {
                mine.push(packet);
            } else {
                self.pause.out.push((to, packet));
            }
        }
        mine
    }

    /// The newest version of `page` player 1 was sent since the last look.
    fn version(&mut self, page: u32) -> Option<wire::Page> {
        self.sent(1)
            .into_iter()
            .rev()
            .find_map(|packet| match packet {
                ToClient::UiPausePage(sent) if sent.page == page => Some(sent),
                _ => None,
            })
    }

    fn at(&self, page: u32, row: u32) -> Reported {
        let serial = self.pause.players[&1].held[&page].serial;
        Reported { page, serial, row }
    }

    fn press(&mut self, page: u32, row: u32) {
        let report = self.at(page, row);
        self.pause.selected(self.now, 1, report);
    }

    fn set(&mut self, page: u32, row: u32, value: u8) {
        let report = self.at(page, row);
        self.pause.set_by_player(self.now, 1, report, value);
    }

    fn open(&mut self, page: u32) {
        self.pause.opened(self.now, 1, page);
    }

    fn closed(&mut self, page: u32, reason: Closed) {
        self.pause.game_closed(self.now, 1, page, reason);
    }

    /// `page:Open` for player 1.
    fn ask(&mut self, page: u32) -> Result<(), Refused> {
        self.pause.open_page(SHOP, &Here, 1, page, self.now)
    }
}

fn opened(page: u32) -> Fired {
    Fired::Opened { page, player: 1 }
}

fn closed(page: u32, reason: &'static str) -> Fired {
    Fired::Closed {
        page,
        player: 1,
        reason,
    }
}

#[test]
fn a_page_is_sent_ahead_before_the_entry_that_names_it() {
    let (mut bench, page) = Bench::showing(garage());
    let packets = bench.sent(1);
    let [
        ToClient::UiPausePage(sent),
        ToClient::UiPauseEntries { entries, game },
    ] = &packets[..]
    else {
        panic!("{packets:?}");
    };
    assert_eq!((sent.page, sent.tab), (page, None));
    assert_eq!(sent.sections[0].rows.len(), 5);
    assert_eq!(sent.sections[0].rows[3].choices.len(), 3);
    assert_eq!(entries[0].pages, [page]);
    assert!(game.is_empty());
    bench.step();
    assert!(bench.sent(1).is_empty(), "nothing changed");
}

#[test]
fn a_game_that_did_not_say_it_can_is_sent_nothing() {
    let (mut bench, page) = Bench::showing(garage());
    bench.pause.left(1);
    bench.sent(1);
    bench.step();
    assert!(bench.sent(1).is_empty());
    assert_eq!(bench.pause.placement(1, 1), Err("unsupported"));
    assert_eq!(bench.ask(page), Err("unsupported"));
}

#[test]
fn pages_have_a_limit_for_the_server_and_for_a_resource() {
    let mut pause = Pause::default();
    let mut make = |resource: &str| pause.create_page(resource, garage(), (3, 2));
    assert!(make("a").is_ok() && make("a").is_ok());
    assert_eq!(make("a"), Err("limit"));
    assert!(make("b").is_ok());
    assert_eq!(make("c"), Err("limit"));
}

#[test]
fn an_entry_for_everyone_is_refused_past_what_a_game_shows() {
    let mut bench = Bench::new();
    let page = bench.pause.create_page(SHOP, garage(), LIMITS).unwrap();
    for _ in 0..wire::MAX_ENTRIES {
        bench.pause.create_entry(entry(vec![page])).unwrap();
    }
    assert_eq!(bench.pause.create_entry(entry(vec![page])), Err("limit"));
    let only_two = Entry {
        visible_to: Some(BTreeSet::from([2])),
        ..entry(vec![page])
    };
    let fifth = bench.pause.create_entry(only_two).unwrap();
    assert_eq!(bench.pause.placement(1, fifth), Err("hidden"));
    assert_eq!(bench.pause.placement(2, fifth), Err("hidden"), "four older");
    assert_eq!(bench.pause.placement(2, 1), Ok("list"));
    assert_eq!(bench.pause.placement(2, 99), Err("gone"));
}

#[test]
fn an_entry_cannot_pass_for_the_platform() {
    let mut bench = Bench::new();
    for label in ["ROME VI", " rome vi store", "~~", "Rome VI Settings"] {
        let named = Entry {
            label: label.into(),
            ..entry(vec![1])
        };
        assert_eq!(bench.pause.create_entry(named), Err("invalid"), "{label}");
    }
    let id = bench.pause.create_entry(entry(vec![1])).unwrap();
    let renamed = Entry {
        label: "Rome VI".into(),
        ..entry(vec![1])
    };
    assert_eq!(bench.pause.set_entry(id, renamed), Err("invalid"));
    assert_eq!(bench.pause.entries[&id].label, "Garage");
}

#[test]
fn words_are_cleaned_and_hidden_rows_left_out() {
    let mut rows = vec![row("bring", RowKind::Action), row("lock", RowKind::Toggle)];
    rows[0].hidden = true;
    rows[1].label = "~r~Lock\n<b>".into();
    let (mut bench, page) = Bench::showing(page(rows));
    let sent = bench.version(page).unwrap();
    assert_eq!(sent.sections[0].rows.len(), 1);
    assert_eq!(sent.sections[0].rows[0].label, " r Lock b ");
    bench.set(page, 0, 0);
    let fired = bench.pause.take_fired();
    assert!(
        matches!(&fired[..], [Fired::Changed { row, .. }] if row == "lock"),
        "the game counts the rows it was sent: {fired:?}"
    );
}

#[test]
fn a_press_counts_only_on_the_version_the_game_has() {
    let (mut bench, page) = Bench::showing(garage());
    let old = bench.at(page, 0);
    bench.press(page, 0);
    let pressed = Fired::Selected {
        page,
        player: 1,
        row: "bring".into(),
        index: 1,
    };
    assert_eq!(bench.pause.take_fired(), [pressed]);
    bench.pause.set_page(SHOP, page, garage());
    bench.step();
    bench.pause.selected(bench.now, 1, old);
    bench.press(page, 1); // a switch is not pressed
    bench.press(page, 4); // nor a text
    bench.press(page, 50); // nor a row it does not have
    let never_sent = Reported {
        page: page + 9,
        ..old
    };
    bench.pause.selected(bench.now, 1, never_sent);
    assert!(bench.pause.take_fired().is_empty());
}

#[test]
fn a_greyed_row_is_not_pressed_or_set() {
    let mut rows = garage();
    for row in &mut rows.sections[0].rows {
        row.disabled = true;
    }
    let (mut bench, page) = Bench::showing(rows);
    bench.press(page, 0);
    bench.press(page, 3);
    bench.set(page, 1, 0);
    assert!(bench.pause.take_fired().is_empty());
    assert_eq!(bench.pause.value(page, 1, "lock"), Some(1));
}

#[test]
fn a_value_is_kept_for_the_player_who_set_it() {
    let (mut bench, page) = Bench::showing(garage());
    bench.set(page, 1, 0);
    bench.set(page, 2, 10);
    bench.set(page, 2, 10); // the same again is no change
    assert_eq!(bench.pause.take_fired().len(), 2);
    assert_eq!(bench.pause.value(page, 1, "horn"), Some(10));
    assert_eq!(bench.pause.value(page, 2, "horn"), Some(1));
    bench.sent(1);
    bench.set(page, 2, 11);
    bench.set(page, 1, 2);
    assert!(bench.pause.take_fired().is_empty());
    assert_eq!(bench.pause.value(page, 1, "horn"), Some(10));
    bench.step();
    let again = bench.version(page).expect("the game is put right");
    assert_eq!(again.sections[0].rows[2].value, 10);
    assert!(bench.pause.set_value(SHOP, page, None, "horn", 3));
    assert_eq!(bench.pause.value(page, 1, "horn"), Some(3), "for everyone");
}

#[test]
fn a_choice_steps_to_the_next_and_from_the_last_to_the_first() {
    let (mut bench, page) = Bench::showing(garage());
    let mut seen = Vec::new();
    for _ in 0..4 {
        bench.press(page, 3);
        bench.step();
        let sent = bench.version(page).expect("the new choice is sent");
        assert_eq!(
            bench.pause.value(page, 1, "colour"),
            Some(sent.sections[0].rows[3].value)
        );
        seen.push(sent.sections[0].rows[3].value);
    }
    assert_eq!(seen, [2, 3, 1, 2]);
    assert_eq!(bench.pause.take_fired().len(), 4);
}

#[test]
fn a_flood_of_reports_is_dropped_and_told_once_a_minute() {
    let (mut bench, page) = Bench::showing(garage());
    let flood = |bench: &mut Bench| {
        for _ in 0..50 {
            bench.press(page, 0);
        }
    };
    flood(&mut bench);
    assert_eq!(bench.pause.take_fired().len(), REPORTS_PER_SECOND);
    let now = bench.now;
    assert_eq!(
        bench.pause.take_dropped(now),
        50 - REPORTS_PER_SECOND as u64
    );
    flood(&mut bench);
    assert_eq!(bench.pause.take_dropped(now), 0, "not so soon");
    assert_eq!(bench.pause.take_dropped(now + TELL_DROPPED), 50);
    bench.now += Duration::from_secs(1);
    bench.press(page, 0);
    assert_eq!(bench.pause.take_fired().len(), 1);
}

#[test]
fn many_edits_are_one_version_a_quarter_second() {
    let (mut bench, page) = Bench::showing(garage());
    bench.sent(1);
    let mut versions = 0;
    for _ in 0..100 {
        bench.pause.set_page(SHOP, page, garage());
        bench.now += Duration::from_millis(10);
        bench.pause.maintain(&BTreeSet::from([1]), bench.now);
        versions += bench.sent(1).len();
    }
    assert!((3..=4).contains(&versions), "{versions} in a second");
}

#[test]
fn a_row_changed_for_one_player_is_theirs_alone() {
    let (mut bench, page) = Bench::showing(garage());
    bench.sent(1);
    bench.sent(2);
    let change = Change {
        label: Some("Only you".into()),
        ..Change::default()
    };
    let pause = &mut bench.pause;
    assert!(pause.set_row_for(SHOP, page, 1, "owned", Some(change)));
    assert!(!pause.set_row_for(SHOP, page, 1, "nothing", None));
    assert!(!pause.set_row_for("other", page, 1, "owned", None));
    bench.step();
    let mine = bench.version(page).unwrap();
    assert_eq!(mine.sections[0].rows[4].label, "Only you");
    assert!(bench.sent(2).is_empty());
    bench.pause.set_row_for(SHOP, page, 1, "owned", None);
    bench.step();
    let mine = bench.version(page).unwrap();
    assert_eq!(mine.sections[0].rows[4].label, "The owned");
}

/// A page whose one row opens `target`.
fn leading_to(target: u32) -> Page {
    page(vec![Row {
        page: Some(target),
        ..row("more", RowKind::Page)
    }])
}

#[test]
fn a_page_row_opens_its_page_in_the_same_tab_and_back_returns() {
    let (mut bench, first) = Bench::showing(garage());
    let second = bench.pause.create_page(SHOP, garage(), LIMITS).unwrap();
    bench.pause.set_page(SHOP, first, leading_to(second));
    bench.step();
    bench.sent(1);
    bench.open(first);
    bench.press(first, 0);
    let shown = bench.version(second).expect("sent at once");
    assert_eq!(shown.tab, Some(first));
    bench.open(second);
    assert_eq!(bench.pause.open_for(first), [1], "it is under the second");
    assert_eq!(bench.pause.open_page_of(SHOP, 1), Some(second));
    bench.closed(second, Closed::Back);
    bench.open(first);
    assert_eq!(
        bench.pause.take_fired(),
        [opened(first), opened(second), closed(second, "back")]
    );
    assert!(
        !bench.pause.players[&1].held.contains_key(&second),
        "it is sent again when it is opened again"
    );
    bench.closed(first, Closed::Busy);
    assert_eq!(bench.pause.take_fired(), [closed(first, "busy")]);
}

#[test]
fn another_tab_closes_everything_of_the_one_before() {
    let mut bench = Bench::new();
    let mut make = |page| bench.pause.create_page(SHOP, page, LIMITS).unwrap();
    let third = make(garage());
    let first = make(leading_to(third));
    let second = make(garage());
    let both = entry(vec![first, second]);
    bench.pause.create_entry(both).unwrap();
    bench.step();
    bench.open(first);
    bench.press(first, 0);
    bench.open(third);
    bench.pause.take_fired();
    bench.open(second);
    assert_eq!(
        bench.pause.take_fired(),
        [closed(third, "back"), closed(first, "back"), opened(second)]
    );
}

fn nothing_left(page: u32) -> [ToClient; 2] {
    [
        ToClient::UiPauseForget { page },
        ToClient::UiPauseEntries {
            entries: vec![],
            game: vec![],
        },
    ]
}

#[test]
fn a_deleted_page_leaves_every_game_and_entry() {
    let (mut bench, page) = Bench::showing(garage());
    bench.open(page);
    bench.sent(1);
    bench.pause.take_fired();
    assert!(!bench.pause.delete_page("other", page));
    assert!(bench.pause.delete_page(SHOP, page));
    assert_eq!(bench.pause.take_fired(), [closed(page, "deleted")]);
    bench.step();
    assert_eq!(bench.sent(1), nothing_left(page));
}

#[test]
fn a_stopped_resource_takes_its_part_with_it_and_hears_nothing() {
    let (mut bench, page) = Bench::showing(garage());
    let hidden = wire::GameEntry {
        name: "store".into(),
        hidden: true,
        label: None,
    };
    bench.pause.set_game_entry(SHOP, hidden).unwrap();
    bench.step();
    bench.open(page);
    bench.pause.take_fired();
    bench.sent(1);
    bench.pause.stopped(SHOP);
    bench.step();
    assert!(bench.pause.take_fired().is_empty());
    assert_eq!(bench.sent(1), nothing_left(page));
}

#[test]
fn a_player_who_left_is_forgotten() {
    let (mut bench, page) = Bench::showing(garage());
    bench.open(page);
    bench.set(page, 2, 9);
    bench.pause.take_fired();
    bench.pause.left(1);
    assert_eq!(bench.pause.take_fired(), [closed(page, "left")]);
    assert_eq!(bench.pause.value(page, 1, "horn"), Some(1));
}

#[test]
fn a_script_cannot_hold_a_player_in_the_menu() {
    let (mut bench, page) = Bench::showing(garage());
    assert_eq!(bench.ask(page), Ok(()));
    assert_eq!(bench.ask(page), Err("limit"));
    bench.now += OPEN_GAP;
    assert_eq!(bench.ask(page), Ok(()));
    bench.open(page);
    bench.closed(page, Closed::Back);
    bench.now += OPEN_GAP;
    assert_eq!(bench.ask(page), Err("limit"), "they just backed out");
    bench.now += OPEN_AFTER_BACK;
    assert_eq!(bench.ask(page), Ok(()));
}

#[test]
fn a_page_opens_only_for_a_player_who_sees_it() {
    let (mut bench, page) = Bench::showing(garage());
    let unshown = bench.pause.create_page(SHOP, garage(), LIMITS).unwrap();
    assert_eq!(bench.ask(unshown), Err("not-shown"));
    assert_eq!(bench.ask(99), Err("gone"));
    let nobody = bench.pause.open_page(SHOP, &Here, 3, page, bench.now);
    assert_eq!(nobody, Err("gone"));
}

#[test]
fn a_page_a_script_asked_for_that_did_not_open_is_told() {
    let (mut bench, page) = Bench::showing(garage());
    bench.ask(page).unwrap();
    bench.closed(page, Closed::Busy);
    bench.closed(page, Closed::Busy);
    assert_eq!(bench.pause.take_fired(), [closed(page, "busy")]);
}

#[test]
fn a_script_closes_a_page_only_where_it_is_open() {
    let (mut bench, page) = Bench::showing(garage());
    assert!(!bench.pause.close_page(SHOP, None, page));
    bench.open(page);
    bench.sent(1);
    assert!(!bench.pause.close_page(SHOP, Some(2), page));
    assert!(bench.pause.close_page(SHOP, None, page));
    assert_eq!(bench.sent(1), [ToClient::UiPauseClose { page }]);
}

#[test]
fn only_a_few_entries_of_the_game_can_be_changed() {
    let mut pause = Pause::default();
    let named = |name: &str, label: Option<&str>| wire::GameEntry {
        name: name.into(),
        hidden: false,
        label: label.map(Into::into),
    };
    for name in wire::PROTECTED_ENTRIES {
        let refused = pause.set_game_entry(SHOP, named(name, Some("X")));
        assert_eq!(refused, Err("protected"));
    }
    let refused = pause.set_game_entry(SHOP, named("casino", Some("X")));
    assert_eq!(refused, Err("unknown"));
    let label = |pause: &Pause| pause.game_entry("store").and_then(|e| e.label.clone());
    let mut set = |resource: &str, words: Option<&str>| {
        pause
            .set_game_entry(resource, named("store", words))
            .unwrap();
        label(&pause)
    };
    assert_eq!(set("a", Some("Shop")).as_deref(), Some("Shop"));
    assert_eq!(set("b", Some("Market")).as_deref(), Some("Market"));
    assert_eq!(set("b", None).as_deref(), Some("Shop"), "b took its back");
    assert!(pause.reset_game_entries("a") && !pause.reset_game_entries("a"));
    assert_eq!(label(&pause), None);
}
