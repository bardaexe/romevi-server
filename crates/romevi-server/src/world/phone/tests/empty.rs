// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Contacts, Messages and News without content: they open and say they are empty.

use romevi_session::phone::Screen;

use super::*;

/// The labels of the apps in `setup`.
fn labels(setup: &Setup) -> Vec<&str> {
    setup.apps.iter().map(|app| app.label.as_str()).collect()
}

fn stock(registry: &mut Registry, word: &str, mode: Mode) {
    registry
        .stock(PLAYER, "r", word, StockChange::Mode(Some(mode)))
        .unwrap();
}

#[test]
fn the_three_open_empty_in_place_of_the_stock_apps() {
    let mut registry = registry();
    let setup = sent(&mut registry).unwrap();
    assert_eq!(labels(&setup), ["Contacts", "Messages", "News"]);
    assert_eq!(setup.hidden, ["messages", "contacts", "news"]);
    assert!(setup.taken.is_empty(), "no tile opens nothing");
    for app in &setup.apps {
        let Screen::Settings(rows) = &app.screen else {
            panic!("{} opens a list screen", app.label)
        };
        assert!(rows.rows[0].starts_with("No "));
        // What is chosen there does nothing.
        let chosen = event(Kind::Selected, Target::App(app.id), 0, false);
        registry.event(PLAYER, chosen, Instant::now());
    }
    assert!(setup.checked().is_ok());
}

#[test]
fn an_article_takes_the_place_of_the_empty_news() {
    let mut registry = registry();
    let empty = sent(&mut registry).unwrap();
    let news = |setup: &Setup| setup.apps.iter().find(|a| a.label == "News").map(|a| a.id);
    let article = Article {
        id: "one".into(),
        headline: "The bridge is open".into(),
        byline: String::new(),
        text: String::new(),
    };
    registry.set_news(PLAYER, "r", None, vec![article]).unwrap();
    let filled = sent(&mut registry).unwrap();
    assert_eq!(news(&filled), news(&empty), "the same app, open or not");
    assert_eq!(filled.apps.len(), empty.apps.len());
}

#[test]
fn what_the_server_or_a_resource_says_goes_first() {
    let mut registry = registry();
    stock(&mut registry, "messages", Mode::Shown);
    stock(&mut registry, "news", Mode::Taken);
    registry.flush(&Defaults::read(|name| {
        (name == "phone_contacts").then_some(false)
    }));
    let Some((_, Order::Phone(setup))) = registry.take_out().pop() else {
        panic!()
    };
    assert!(setup.apps.is_empty());
    assert_eq!(setup.hidden, ["contacts"]);
    assert_eq!(setup.taken, ["news"]);
}

#[test]
fn the_apps_of_resources_have_the_room_first() {
    let mut registry = registry();
    for _ in 0..MAX_APPS {
        registry
            .add_app(true, PLAYER, "r", rows(&["a", "b"]))
            .unwrap();
    }
    let setup = sent(&mut registry).unwrap();
    assert_eq!(setup.apps.len(), MAX_APPS);
    assert!(setup.apps.iter().all(|app| app.label == "Bank"));
}
