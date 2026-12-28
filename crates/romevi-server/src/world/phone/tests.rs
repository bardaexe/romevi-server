// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::Order;
use romevi_session::phone::{
    self, Event, Kind, MAX_APPS, REPORTS_PER_SECOND, Rows, Setup, Support, Target,
};

use super::*;

mod apps;
mod empty;
mod entries;
mod models;
mod parts;

const PLAYER: u64 = 7;

fn rows(rows: &[&str]) -> AppSpec {
    AppSpec {
        label: "Bank".into(),
        rows: Some(Rows {
            title: String::new(),
            subtitle: String::new(),
            rows: rows.iter().map(|r| (*r).to_owned()).collect(),
            section: String::new(),
            list: vec!["a".into(), "b".into()],
        }),
        ..AppSpec::default()
    }
}

fn registry() -> Registry {
    let mut registry = Registry::default();
    registry.joined(PLAYER, "Player");
    registry.support(PLAYER, Support::ALL);
    registry
}

fn sent(registry: &mut Registry) -> Option<Setup> {
    registry.flush(&Defaults::default());
    registry
        .take_out()
        .into_iter()
        .filter_map(|(_, order)| match order {
            Order::Phone(setup) => Some(setup),
            _ => None,
        })
        .next_back()
}

fn event(kind: Kind, app: Target, row: u32, list: bool) -> Event {
    Event {
        kind,
        app,
        row,
        list,
        album: None,
    }
}

/// A tiny PNG's first bytes: the signature and a header of `side` by `side`.
fn png(side: u32) -> Vec<u8> {
    let mut bytes = vec![
        0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', 0, 0, 0, 13,
    ];
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&side.to_be_bytes());
    bytes.extend_from_slice(&side.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
    bytes
}

#[test]
fn an_app_is_sent_once_and_the_stock_contacts_gives_way() {
    let mut registry = registry();
    let id = registry
        .add_app(true, PLAYER, "bank", rows(&["Balance", "Pay"]))
        .unwrap();
    let setup = sent(&mut registry).unwrap();
    assert_eq!(setup.apps[0].id, id);
    assert!(setup.hidden.contains(&phone::CONTACTS.to_owned()));
    assert!(
        sent(&mut registry).is_none(),
        "nothing changed: nothing is sent"
    );
    // Off: no new app.
    assert_eq!(
        registry.add_app(false, PLAYER, "bank", rows(&["a", "b"])),
        Err(OFF)
    );
}

#[test]
fn apps_are_checked_and_limited() {
    let mut registry = registry();
    assert_eq!(
        registry.add_app(true, PLAYER, "r", rows(&["one"])),
        Err(INVALID)
    );
    assert_eq!(
        registry.add_app(true, 99, "r", rows(&["a", "b"])),
        Err(GONE)
    );
    for _ in 0..MAX_APPS {
        registry
            .add_app(true, PLAYER, "r", rows(&["a", "b"]))
            .unwrap();
    }
    assert_eq!(
        registry.add_app(true, PLAYER, "r", rows(&["a", "b"])),
        Err(LIMIT)
    );
    registry.support(
        PLAYER,
        Support {
            apps: false,
            pictures: true,
        },
    );
    assert_eq!(registry.supported(true, PLAYER), Err(UNSUPPORTED));
}

#[test]
fn only_the_owner_changes_an_app_and_its_resource_stopping_takes_it() {
    let mut registry = registry();
    let id = registry
        .add_app(true, PLAYER, "bank", rows(&["a", "b"]))
        .unwrap();
    assert_eq!(registry.set_app("other", id, rows(&["c", "d"])), Err(GONE));
    assert!(!registry.remove_app("other", id));
    registry.set_app("bank", id, rows(&["c", "d"])).unwrap();
    assert_eq!(registry.apps_of(PLAYER, "bank"), vec![id]);
    registry.stopped("bank");
    assert!(registry.apps_of(PLAYER, "bank").is_empty());
}

#[test]
fn reports_name_only_rows_the_app_shows() {
    let mut registry = registry();
    let id = registry
        .add_app(true, PLAYER, "bank", rows(&["a", "b", "c"]))
        .unwrap();
    let now = Instant::now();
    registry.event(PLAYER, event(Kind::Opened, Target::App(id), 0, false), now);
    registry.event(
        PLAYER,
        event(Kind::Selected, Target::App(id), 2, false),
        now,
    );
    registry.event(
        PLAYER,
        event(Kind::Selected, Target::App(id), 3, false),
        now,
    );
    registry.event(PLAYER, event(Kind::Selected, Target::App(id), 1, true), now);
    registry.event(PLAYER, event(Kind::Selected, Target::App(id), 2, true), now);
    registry.event(
        PLAYER,
        event(Kind::Selected, Target::App(id + 1), 0, false),
        now,
    );
    let fired = registry.take_fired();
    assert_eq!(
        fired,
        vec![
            Fired::Opened {
                app: id,
                player: PLAYER
            },
            Fired::Selected {
                app: id,
                player: PLAYER,
                row: 2,
                list: false
            },
            Fired::Selected {
                app: id,
                player: PLAYER,
                row: 1,
                list: true
            },
        ]
    );
    assert_eq!(
        fired[1].hook().1[2],
        serde_json::json!(3),
        "rows count from 1 for scripts"
    );
}

#[test]
fn reports_past_the_rate_are_dropped() {
    let mut registry = registry();
    let now = Instant::now();
    for _ in 0..REPORTS_PER_SECOND + 5 {
        registry.event(
            PLAYER,
            event(Kind::Opened, Target::Stock("camera".into()), 0, false),
            now,
        );
    }
    assert_eq!(registry.take_fired().len(), REPORTS_PER_SECOND);
    let later = now + Duration::from_secs(1);
    registry.event(
        PLAYER,
        event(Kind::Opened, Target::Stock("news".into()), 0, false),
        later,
    );
    assert_eq!(registry.take_fired().len(), 2, "news opens, camera closes");
}

#[test]
fn the_phone_state_says_out_and_away() {
    let mut registry = registry();
    let now = Instant::now();
    registry.reported_state(PLAYER, phone::AWAY, now);
    registry.reported_state(PLAYER, phone::HOME, now);
    registry.reported_state(PLAYER, phone::AWAY, now);
    assert_eq!(
        registry.take_fired(),
        vec![
            Fired::State {
                player: PLAYER,
                state: "home",
                before: "away"
            },
            Fired::PhoneOpened { player: PLAYER },
            Fired::State {
                player: PLAYER,
                state: "away",
                before: "home"
            },
            Fired::PhoneClosed { player: PLAYER },
        ]
    );
    assert_eq!(registry.state(PLAYER), Some("away"));
}

#[test]
fn pictures_are_checked_named_by_contents_and_sent_before_the_setup() {
    let mut registry = registry();
    assert_eq!(
        registry.set_picture(true, PLAYER, "r", "icon", b"text"),
        Err(NOT_PNG)
    );
    assert_eq!(
        registry.set_picture(true, PLAYER, "r", "icon", &png(1024)),
        Err(TOO_LARGE)
    );
    registry
        .set_picture(true, PLAYER, "r", "icon", &png(64))
        .unwrap();
    let mut spec = rows(&["a", "b"]);
    spec.icon = Some("icon".into());
    registry.add_app(true, PLAYER, "r", spec).unwrap();
    registry.flush(&Defaults::default());
    let out = registry.take_out();
    let (Order::PhonePicture(picture), Order::Phone(setup)) = (&out[0].1, &out[1].1) else {
        panic!("a picture, then the setup")
    };
    assert_eq!(
        setup.apps[0].icon,
        Some(phone::Icon::Picture(picture.name.clone()))
    );
    // A reconnect sends it again; the same bytes again are not a new picture.
    registry
        .set_picture(true, PLAYER, "r", "icon", &png(64))
        .unwrap();
    registry.reconnected(PLAYER);
    registry.flush(&Defaults::default());
    assert!(
        registry.take_out().is_empty(),
        "nothing before the game says what it can do"
    );
    registry.support(PLAYER, Support::ALL);
    registry.flush(&Defaults::default());
    assert_eq!(registry.take_out().len(), 2);
    for side in 1..=phone::MAX_PICTURES as u32 {
        let _ = registry.set_picture(true, PLAYER, "r", &format!("p{side}"), &png(side));
    }
    assert_eq!(
        registry.set_picture(true, PLAYER, "r", "last", &png(99)),
        Err(LIMIT)
    );
}

#[test]
fn the_settings_and_resources_set_the_stock_apps() {
    let defaults = Defaults::read(|name| {
        ["phone_app_news", "phone_contacts"]
            .contains(&name)
            .then_some(false)
    });
    assert_eq!(defaults.contacts, Mode::Hidden);
    assert_eq!(defaults.apps.get("news"), Some(&Mode::Hidden));
    let mut registry = registry();
    registry
        .stock(PLAYER, "r", "news", StockChange::Mode(Some(Mode::Shown)))
        .unwrap();
    registry
        .stock(PLAYER, "r", "taxi", StockChange::Badge(true))
        .unwrap();
    registry
        .stock(PLAYER, "r", "camera", StockChange::Enabled(false))
        .unwrap();
    assert_eq!(
        registry.stock(
            PLAYER,
            "r",
            "contacts",
            StockChange::Mode(Some(Mode::Shown))
        ),
        Err(UNSUPPORTED)
    );
    registry.flush(&defaults);
    let Some((_, Order::Phone(setup))) = registry.take_out().pop() else {
        panic!()
    };
    // Messages has no content: its empty look stands in for the stock app.
    assert_eq!(
        setup.hidden,
        vec!["messages".to_owned(), "contacts".to_owned()]
    );
    assert_eq!(setup.taken, Vec::<String>::new());
    assert_eq!(
        (setup.badges, setup.disabled),
        (vec!["taxi".to_owned()], vec!["camera".to_owned()])
    );
    registry.stopped("r");
    assert_eq!(
        registry.stock_mode(PLAYER, "news", &defaults),
        Some(Mode::Hidden)
    );
}
