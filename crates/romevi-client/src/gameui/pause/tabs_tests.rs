// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The tabs against a made-up game: what it is given to show, and what the server is told.

use super::*;
use romevi_game::ui::pause::model::Form;
use romevi_session::gameui::pause::{Entry, Row, Section};

/// A game that keeps what it was given.
#[derive(Default)]
struct Made {
    version: u32,
    views: BTreeMap<usize, View>,
    shown: Vec<usize>,
    rebuilds: usize,
    closed: bool,
}

impl Menu for Made {
    fn write(&mut self, tab: usize, view: &View) -> u32 {
        self.version += 2;
        self.views.insert(tab, view.clone());
        self.version
    }
    fn show(&mut self, tabs: &[usize]) {
        self.shown = tabs.to_vec();
    }
    fn rebuild(&mut self) {
        self.rebuilds += 1;
    }
    fn close(&mut self) {
        self.closed = true;
    }
}

fn page(id: u32, serial: u32) -> Page {
    let row = |kind, value| Row {
        kind,
        label: "Row".into(),
        value,
        choices: vec!["Red".into(), "Blue".into()],
        ..Row::default()
    };
    Page {
        page: id,
        serial,
        title: format!("Page {id}"),
        back: "Back".into(),
        sections: vec![Section {
            title: String::new(),
            rows: vec![
                row(RowKind::Action, 0),
                row(RowKind::Toggle, 1),
                row(RowKind::Slider, 10),
                row(RowKind::Page, 0),
            ],
        }],
        ..Page::default()
    }
}

fn entries(pages: &[u32]) -> ToClient {
    ToClient::UiPauseEntries {
        entries: vec![Entry {
            id: 1,
            label: "Garage".into(),
            pages: pages.to_vec(),
            in_settings: false,
        }],
        game: vec![],
    }
}

/// The tabs, their game, a clock, and what the server was told.
struct Bench {
    tabs: Tabs,
    game: Made,
    now: Instant,
    out: Vec<ToServer>,
}

impl Bench {
    /// With pages 1 and 2 in tabs 0 and 1.
    fn new() -> Self {
        let mut bench = Self {
            tabs: Tabs::default(),
            game: Made::default(),
            now: Instant::now(),
            out: Vec::new(),
        };
        bench.receive(ToClient::UiPausePage(page(1, 10)));
        bench.receive(ToClient::UiPausePage(page(2, 20)));
        bench.receive(entries(&[1, 2]));
        bench.flush();
        bench
    }

    fn receive(&mut self, packet: ToClient) {
        self.tabs.receive(packet, &mut self.game, &mut self.out);
    }

    fn flush(&mut self) {
        self.now += Duration::from_secs(1);
        self.tabs.flush(Forms::default(), self.now, &mut self.game);
    }

    fn see(&mut self, screen: Screen) {
        self.tabs.on_screen(screen, &mut self.out);
    }

    /// Press `row` of `tab` as the game shows it now.
    fn press(&mut self, tab: usize, row: usize) {
        let version = self.tabs.tabs[tab].versions.back().unwrap().version;
        let event = Event::Pressed { tab, row, version };
        self.tabs.event(event, &mut self.out);
    }

    fn told(&mut self) -> Vec<ToServer> {
        std::mem::take(&mut self.out)
    }

    /// Page 3 opened from page 1's last row, both on screen.
    fn nested(&mut self) {
        self.see(Screen::Ours(0));
        self.press(0, 3);
        let over = Page {
            tab: Some(1),
            ..page(3, 30)
        };
        self.receive(ToClient::UiPausePage(over));
        self.flush();
    }
}

fn opened(page: u32, serial: u32) -> ToServer {
    ToServer::UiPauseOpened { page, serial }
}

fn closed(page: u32, reason: Closed) -> ToServer {
    ToServer::UiPauseClosed { page, reason }
}

#[test]
fn each_page_of_an_entry_gets_a_tab_that_stays_its_own() {
    let mut bench = Bench::new();
    assert_eq!(bench.game.shown, [0, 1]);
    assert_eq!(bench.game.views[&1].label, "Page 2");
    bench.receive(ToClient::UiPausePage(page(4, 40)));
    bench.receive(entries(&[2, 4]));
    bench.flush();
    assert_eq!(bench.game.shown, [1, 0], "2 kept its tab, 4 took 1's");
    assert_eq!(bench.game.views[&0].label, "Page 4");
    assert!(bench.told().is_empty());
}

#[test]
fn a_page_named_before_it_came_is_shown_when_it_came() {
    let mut bench = Bench::new();
    bench.receive(entries(&[1, 9]));
    bench.flush();
    assert_eq!(bench.game.shown, [0]);
    bench.receive(ToClient::UiPausePage(page(9, 90)));
    bench.flush();
    assert_eq!(bench.game.shown, [0, 1], "now it is");
}

#[test]
fn presses_are_told_by_the_page_and_the_serial_the_player_saw() {
    let mut bench = Bench::new();
    bench.see(Screen::Ours(0));
    let old = bench.tabs.tabs[0].versions.back().unwrap().version;
    bench.receive(ToClient::UiPausePage(page(1, 11)));
    bench.flush();
    let press = |version| Event::Pressed {
        tab: 0,
        row: 0,
        version,
    };
    bench.tabs.event(press(old), &mut bench.out);
    bench.press(0, 0);
    bench.tabs.event(press(999), &mut bench.out);
    // Only for the log.
    bench.tabs.event(Event::NoButton { tab: 0 }, &mut bench.out);
    let selected = |serial| ToServer::UiPauseSelected {
        page: 1,
        serial,
        row: 0,
    };
    assert_eq!(bench.told(), [opened(1, 10), selected(10), selected(11)]);
}

#[test]
fn a_switch_that_is_a_button_turns_with_each_press_and_a_gauge_goes_round() {
    let mut bench = Bench::new();
    bench.press(0, 1);
    bench.press(0, 1);
    bench.press(0, 2);
    let changed = |row, value| ToServer::UiPauseChanged {
        page: 1,
        serial: 10,
        row,
        value,
    };
    assert_eq!(bench.told(), [changed(1, 0), changed(1, 1), changed(2, 0)]);
    bench.flush();
    let rows = &bench.game.views[&0].sections[0].rows;
    assert_eq!(
        (rows[1].label.as_str(), rows[2].label.as_str()),
        ("Row: On", "Row: 0")
    );
}

#[test]
fn a_switch_of_the_game_is_told_with_its_value_and_not_built_again() {
    let mut bench = Bench::new();
    bench.see(Screen::Ours(0));
    let forms = Forms {
        switch: true,
        gauge: true,
    };
    bench.now += Duration::from_secs(1);
    bench.tabs.flush(forms, bench.now, &mut bench.game);
    assert_eq!(bench.game.views[&0].sections[0].rows[1].form, Form::Switch);
    bench.told();
    let rebuilds = bench.game.rebuilds;
    let set = Event::Set {
        tab: 0,
        row: 1,
        version: bench.tabs.tabs[0].versions.back().unwrap().version,
        value: 0,
    };
    bench.tabs.event(set, &mut bench.out);
    bench.now += Duration::from_secs(1);
    bench.tabs.flush(forms, bench.now, &mut bench.game);
    assert_eq!(bench.game.rebuilds, rebuilds);
    assert_eq!(bench.tabs.pages[&1].sections[0].rows[1].value, 0);
    assert_eq!(bench.told().len(), 1);
}

#[test]
fn a_page_opened_from_a_row_is_left_by_its_back_row() {
    let mut bench = Bench::new();
    bench.nested();
    assert_eq!(bench.game.views[&0].label, "Page 1", "the tab's name stays");
    assert_eq!(bench.game.views[&0].sections[0].rows.len(), 5);
    bench.press(0, 4);
    bench.flush();
    assert_eq!(bench.game.views[&0].sections[0].rows.len(), 4);
    let asked = ToServer::UiPauseSelected {
        page: 1,
        serial: 10,
        row: 3,
    };
    assert_eq!(
        bench.told(),
        [
            opened(1, 10),
            asked,
            opened(3, 30),
            closed(3, Closed::Back),
            opened(1, 10)
        ]
    );
    assert!(!bench.tabs.pages.contains_key(&3));
}

#[test]
fn another_tab_and_leaving_close_what_was_open() {
    let mut bench = Bench::new();
    bench.nested();
    bench.told();
    bench.see(Screen::Ours(1));
    assert_eq!(bench.told(), [closed(1, Closed::Back), opened(2, 20)]);
    bench.flush();
    assert_eq!(
        bench.game.views[&0].sections[0].rows.len(),
        4,
        "page 1 again"
    );
    bench.see(Screen::Covered);
    bench.see(Screen::Covered);
    assert_eq!(bench.told(), [closed(2, Closed::Busy)]);
    bench.see(Screen::Closed);
    assert!(bench.told().is_empty());
}

#[test]
fn a_page_for_a_tab_the_player_left_is_not_opened() {
    let mut bench = Bench::new();
    let late = Page {
        tab: Some(1),
        ..page(3, 30)
    };
    bench.receive(ToClient::UiPausePage(late));
    assert!(bench.told().is_empty());
    assert!(!bench.tabs.pages.contains_key(&3));
}

#[test]
fn the_tab_on_screen_is_built_at_most_four_times_a_second() {
    let mut bench = Bench::new();
    bench.see(Screen::Ours(0));
    for serial in 0..100 {
        bench.receive(ToClient::UiPausePage(page(1, 100 + serial)));
        bench.now += Duration::from_millis(10);
        bench
            .tabs
            .flush(Forms::default(), bench.now, &mut bench.game);
    }
    assert_eq!(bench.game.rebuilds, 4);
    for _ in 0..50 {
        bench.receive(ToClient::UiPausePage(page(2, 200)));
        bench.flush();
    }
    assert_eq!(bench.game.rebuilds, 5, "one that is not on screen is not");
}

#[test]
fn a_page_that_goes_while_it_is_open_says_so_and_its_tab_goes_later() {
    let mut bench = Bench::new();
    bench.see(Screen::Ours(0));
    bench.told();
    bench.receive(ToClient::UiPauseForget { page: 1 });
    bench.receive(entries(&[2]));
    bench.flush();
    let words = &bench.game.views[&0].sections[0].rows[0].label;
    assert_eq!(words, "This page is no longer available.");
    assert_eq!(bench.game.shown, [1]);
    bench.receive(ToClient::UiPausePage(page(5, 50)));
    bench.receive(entries(&[2, 5]));
    bench.flush();
    assert_eq!(bench.game.shown, [1, 2], "not the tab that is still open");
    bench.see(Screen::Game);
    assert!(bench.told().is_empty(), "the server closed it already");
    assert!(!bench.tabs.tabs[0].gone);
}

#[test]
fn a_page_the_server_closes_is_left() {
    let mut bench = Bench::new();
    bench.nested();
    bench.told();
    bench.receive(ToClient::UiPauseClose { page: 3 });
    assert!(!bench.game.closed, "page 1 is shown again");
    bench.receive(ToClient::UiPauseClose { page: 2 });
    assert!(!bench.game.closed, "it is not open");
    bench.receive(ToClient::UiPauseClose { page: 1 });
    assert!(bench.game.closed);
    bench.told();
    bench.see(Screen::Ours(0));
    assert!(bench.told().is_empty(), "the menu still goes away");
    bench.see(Screen::Closed);
    bench.see(Screen::Ours(0));
    assert_eq!(bench.told(), [opened(1, 10)]);
}

#[test]
fn nothing_is_left_after_the_server() {
    let mut bench = Bench::new();
    bench.see(Screen::Ours(0));
    bench.told();
    bench.tabs.clear(&mut bench.game);
    assert!(bench.game.shown.is_empty());
    assert!(bench.tabs.idle() && bench.tabs.pages.is_empty());
    for view in bench.game.views.values() {
        assert!(!view.label.contains("Page"), "{view:?}");
    }
}
