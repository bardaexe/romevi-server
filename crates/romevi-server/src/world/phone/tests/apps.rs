// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The apps of resources that show a page or a list of their own, and whose phone it is.

use romevi_session::packet::ToClient;
use romevi_session::phone::Screen;
use romevi_session::phone::apps::{Content, MAX_PAGE_MESSAGE, Owner, Shown, Tell};
use serde_json::json;

use super::entries::{entry, showing, told};
use super::*;

const MINE: &str = "notes";

fn page() -> AppSpec {
    AppSpec {
        label: "Notes".into(),
        page: Some(PageSpec {
            page: "ui/notes.html".into(),
            sideways: true,
            ..PageSpec::default()
        }),
        ..AppSpec::default()
    }
}

fn list(label: &str) -> AppSpec {
    AppSpec {
        label: label.into(),
        list: Some(ListSpec::default()),
        ..AppSpec::default()
    }
}

#[test]
fn a_page_app_is_told_to_a_game_that_shows_it() {
    let mut registry = showing();
    let notes = registry.add_app(true, PLAYER, MINE, page()).unwrap();
    let setup = sent(&mut registry).unwrap();
    assert_eq!(setup.apps[0].screen, Screen::None);
    let content = Content::Page {
        resource: MINE.into(),
        page: "ui/notes.html".into(),
        sideways: true,
        keyboard: false,
        cursor: false,
    };
    let shown = Shown {
        app: notes,
        content,
    };
    let packets = told(&mut registry);
    assert!(packets.contains(&ToClient::PhoneApps { apps: vec![shown] }));
    let entries = registry.add_entry(true, PLAYER, MINE, Target::App(notes), entry("x"));
    assert_eq!(entries, Err(INVALID), "a page holds no entries");
}

#[test]
fn an_older_game_says_that_a_page_needs_a_newer_one() {
    let mut registry = registry();
    let notes = registry.add_app(true, PLAYER, MINE, page()).unwrap();
    let setup = sent(&mut registry).unwrap();
    let Screen::Settings(rows) = &setup.apps[0].screen else {
        panic!("no words in its place: {setup:?}");
    };
    assert_eq!(rows.rows[0], "This app needs a newer ROME VI");
    let told = registry.tell_app(PLAYER, MINE, &Target::App(notes), Tell::Open);
    assert_eq!(told, Err(UNSUPPORTED));
}

#[test]
fn an_app_is_told_only_what_its_own_resource_says() {
    let mut registry = showing();
    let notes = registry.add_app(true, PLAYER, MINE, page()).unwrap();
    let app = Target::App(notes);
    told(&mut registry);
    let other = registry.tell_app(PLAYER, "other", &app, Tell::Open);
    assert_eq!(other, Err(GONE));
    registry.tell_app(PLAYER, MINE, &app, Tell::Open).unwrap();
    let open = ToClient::PhoneApp {
        tell: Tell::Open(notes),
    };
    assert_eq!(registry.take_packets(), [(PLAYER, open)]);
    let long = json!("x".repeat(MAX_PAGE_MESSAGE));
    let message = |app| Tell::Message { app, data: long };
    let over = registry.tell_app(PLAYER, MINE, &app, message);
    assert_eq!(over, Err(TOO_LARGE));
}

#[test]
fn apps_stand_in_their_order_with_their_numbers() {
    let mut registry = showing();
    let numbered = |label: &str, number: u32| AppSpec {
        number,
        ..list(label)
    };
    let first = AppSpec {
        order: -1,
        ..list("First")
    };
    for spec in [numbered("Mail", 3), numbered("Jobs", 40), first] {
        registry.add_app(true, PLAYER, MINE, spec).unwrap();
    }
    let setup = sent(&mut registry).unwrap();
    let apps: Vec<(&str, bool)> = setup
        .apps
        .iter()
        .take(3)
        .map(|app| (app.label.as_str(), app.badge))
        .collect();
    assert_eq!(
        apps,
        [("First", false), ("Mail (3)", true), ("Jobs (9+)", true)]
    );
}

#[test]
fn the_owner_is_the_player_until_a_resource_says_another() {
    let mut registry = showing();
    let owner = |registry: &mut Registry| {
        let packets = told(registry).into_iter();
        packets
            .filter_map(|packet| match packet {
                ToClient::PhoneOwner(owner) => Some(owner),
                _ => None,
            })
            .next_back()
    };
    let named = |name: &str| {
        Some(Owner {
            name: name.into(),
            picture: None,
        })
    };
    assert_eq!(owner(&mut registry), named("Player"));
    let sam = OwnerSpec {
        name: Some("Sam Reyes".into()),
        picture: None,
    };
    registry.set_owner(PLAYER, MINE, Some(sam.clone())).unwrap();
    assert_eq!(owner(&mut registry), named("Sam Reyes"));
    assert_eq!(owner(&mut registry), None, "told once");
    registry.stopped(MINE);
    assert_eq!(
        owner(&mut registry),
        named("Player"),
        "it goes with its resource"
    );
    let nameless = OwnerSpec {
        name: Some(String::new()),
        ..sam
    };
    let refused = registry.set_owner(PLAYER, MINE, Some(nameless));
    assert_eq!(refused, Err(INVALID));
}
