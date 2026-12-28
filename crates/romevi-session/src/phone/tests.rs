// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::Order;
use crate::packet::{ToClient, ToServer};
use serde_json::json;

fn bank() -> App {
    App {
        id: 3,
        label: "Bank".into(),
        icon: Some(Icon::Picture("bank.icon".into())),
        screen: Screen::Settings(Rows {
            title: "Maze Bank".into(),
            subtitle: "Balance: $500".into(),
            rows: vec!["Deposit".into(), "Transfers".into()],
            section: String::new(),
            list: vec!["To Anna".into(), "To Ben".into()],
        }),
        badge: true,
    }
}

fn setup() -> Setup {
    Setup {
        apps: vec![bank()],
        hidden: vec![CONTACTS.into()],
        taken: vec!["camera".into()],
        badges: vec!["messages".into()],
        disabled: vec!["camera".into()],
    }
}

#[test]
fn a_setup_travels_as_the_order_phone_and_comes_back_the_same() {
    let packet = ToClient::Order(Order::Phone(setup()));
    let bytes = packet.encode().unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["order"], json!("phone"));
    assert_eq!(value["apps"][0]["icon"], json!({"picture": "bank.icon"}));
    assert_eq!(
        value["apps"][0]["screen"]["settings"]["rows"][1],
        json!("Transfers")
    );
    assert_eq!(ToClient::decode(&bytes).unwrap(), packet);
    assert_eq!(setup().checked().unwrap(), setup());
}

#[test]
fn a_setup_out_of_its_limits_is_refused() {
    let mut many = setup();
    many.apps = (1..=MAX_APPS as u32 + 1)
        .map(|id| App { id, ..bank() })
        .collect();
    assert!(many.checked().is_err());
    let mut twice = setup();
    twice.apps.push(bank());
    assert!(twice.checked().is_err());
    let mut unknown = setup();
    unknown.hidden.push("calculator".into());
    assert!(unknown.checked().is_err());
    let mut long = setup();
    long.apps[0].label = "x".repeat(MAX_LABEL + 1);
    assert!(long.checked().is_err());
    let mut rows = setup();
    rows.apps[0].screen = Screen::Settings(Rows {
        rows: vec!["a".into(); MAX_ROWS + 1],
        ..Rows::default()
    });
    assert!(rows.checked().is_err());
    let mut none = setup();
    none.apps[0].screen = Screen::Settings(Rows::default());
    assert!(
        none.checked().is_err(),
        "a Settings screen has a row at least"
    );
    let mut list = setup();
    list.apps[0].screen = Screen::Settings(Rows {
        rows: vec!["a".into(), "b".into()],
        list: vec!["b".into(); MAX_LIST + 1],
        ..Rows::default()
    });
    assert!(list.checked().is_err());
    let mut control = setup();
    control.apps[0].label = "Ba\nnk".into();
    assert!(control.checked().is_err());
    let mut zero = setup();
    zero.apps[0].id = 0;
    assert!(zero.checked().is_err());
}

#[test]
fn a_gallery_names_its_pictures_within_its_limits() {
    let album = |photos: usize| Album {
        title: "Holiday".into(),
        cover: None,
        photos: (0..photos).map(|i| format!("res.p{i}")).collect(),
    };
    let mut gallery = setup();
    gallery.apps[0].screen = Screen::Gallery(vec![album(2), album(1)]);
    let gallery = gallery.checked().unwrap();
    assert_eq!(gallery.pictures(), vec!["bank.icon", "res.p0", "res.p1"]);
    let mut full = setup();
    full.apps[0].screen = Screen::Gallery(vec![album(MAX_PHOTOS + 1)]);
    assert!(full.checked().is_err());
    let mut albums = setup();
    albums.apps[0].screen = Screen::Gallery(vec![album(1); MAX_ALBUMS + 1]);
    assert!(albums.checked().is_err());
    let mut named = setup();
    named.apps[0].screen = Screen::Gallery(vec![Album {
        cover: Some("bad name".into()),
        ..album(1)
    }]);
    assert!(named.checked().is_err());
}

#[test]
fn a_picture_has_a_plain_name_and_a_bounded_size() {
    let picture = Picture {
        name: "bank.icon".into(),
        png: "iVBORw0KGgo=".into(),
    };
    assert_eq!(picture.clone().checked().unwrap(), picture);
    assert!(
        Picture {
            name: "../x".into(),
            ..picture.clone()
        }
        .checked()
        .is_err()
    );
    assert!(
        Picture {
            png: String::new(),
            ..picture.clone()
        }
        .checked()
        .is_err()
    );
    assert!(
        Picture {
            png: "A".repeat(MAX_PICTURE_BYTES * 2),
            ..picture
        }
        .checked()
        .is_err()
    );
}

#[test]
fn the_reports_read_as_written() {
    let event: ToServer = serde_json::from_value(json!({
        "t": "phone.event", "kind": "selected", "app": {"app": 3}, "row": 1, "list": true
    }))
    .unwrap();
    assert_eq!(
        event,
        ToServer::PhoneEvent(Event {
            kind: Kind::Selected,
            app: Target::App(3),
            row: 1,
            list: true,
            album: None,
        })
    );
    let opened: ToServer = serde_json::from_value(json!({
        "t": "phone.event", "kind": "opened", "app": {"stock": "settings"}
    }))
    .unwrap();
    let ToServer::PhoneEvent(opened) = opened else {
        panic!("not an event")
    };
    assert_eq!(
        opened.clone().app.checked().unwrap(),
        Target::Stock(SETTINGS.into())
    );
    assert!(Target::Stock("calculator".into()).checked().is_err());
    let state: ToServer = serde_json::from_value(json!({"t": "phone.state", "state": 9})).unwrap();
    assert_eq!(state, ToServer::PhoneState { state: HOME });
    let support: ToServer =
        serde_json::from_value(json!({"t": "phone.support", "apps": true, "pictures": false}))
            .unwrap();
    assert_eq!(
        support,
        ToServer::PhoneSupport(Support {
            apps: true,
            pictures: false
        })
    );
}

#[test]
fn the_states_have_their_words() {
    assert_eq!(state_word(AWAY), "away");
    assert_eq!(state_word(HOME), "home");
    assert_eq!(state_word(CLOSING_FROM_CAMERA), "closing");
    assert_eq!(state_word(7), "other");
    assert!(STOCK_APPS.contains(&CONTACTS));
    assert!(is_stock(SETTINGS) && is_stock(GALLERY));
}

#[test]
fn the_phone_in_hand_rides_in_the_action_flags() {
    use crate::action;
    for state in action::PHONE_STATES {
        let flags = action::phone_bits(state) | action::DEAD;
        assert_eq!(action::phone_state(flags), Some(state));
        assert_eq!(flags & !action::KNOWN, 0);
    }
    assert_eq!(action::phone_bits(AWAY), 0);
    assert_eq!(
        action::phone_bits(7),
        0,
        "a state no game named does not travel"
    );
    assert_eq!(action::phone_state(0), None);
    assert_eq!(
        action::phone_state(action::PHONE),
        None,
        "the last place is no state"
    );
}

#[test]
fn phone_models_keep_only_the_game_s_phones_by_player() {
    use crate::order::PhoneModels;
    use std::collections::BTreeMap;
    let mut table = BTreeMap::new();
    let told = |players: Vec<(u64, u64)>| PhoneModels { players };
    told(vec![(1, MODELS[2]), (2, MODELS[4])]).apply(&mut table);
    assert_eq!(table, BTreeMap::from([(1, MODELS[2]), (2, MODELS[4])]));
    // Model 0 gives the game's pick back; a key that is no phone of the game is never kept.
    told(vec![(1, 0), (2, 0x1234)]).apply(&mut table);
    assert!(table.is_empty());
    assert!(MODELS.iter().all(|&model| is_model(model)));
    assert!(!is_model(0));
}

#[test]
fn the_apps_packets_keep_their_words() {
    use crate::packet::ToClient;
    use crate::phone::apps::{Act, Content, Done, Owner, Row, Shown, Tell, View};
    use serde_json::to_value;
    let apps = ToClient::PhoneApps {
        apps: vec![Shown {
            app: 4,
            content: Content::List,
        }],
    };
    let view = ToClient::PhoneView(View {
        app: 4,
        serial: 2,
        title: "Jobs".into(),
        rows: vec![Row {
            key: 9,
            label: "Delivery".into(),
            ..Row::default()
        }],
        ..View::default()
    });
    let owner = ToClient::PhoneOwner(Owner {
        name: "Sam".into(),
        picture: None,
    });
    let tell = ToClient::PhoneApp {
        tell: Tell::Focus {
            app: 4,
            focus: true,
            cursor: false,
        },
    };
    for packet in [apps, view, owner, tell] {
        let back: ToClient = serde_json::from_value(to_value(&packet).unwrap()).unwrap();
        assert_eq!(back, packet);
    }
    let act = ToServer::PhoneAct(Done {
        app: 4,
        serial: 2,
        act: Act::Text("hello".into()),
    });
    let back: ToServer = serde_json::from_value(to_value(&act).unwrap()).unwrap();
    assert_eq!(back, act);
}

#[test]
fn a_written_text_is_cut_and_cleaned() {
    use crate::phone::apps::{Act, MAX_WRITTEN};
    assert_eq!(Act::Text(" \n ".into()).checked(), None);
    assert_eq!(Act::Back.checked(), Some(Act::Back));
    let Some(Act::Text(long)) = Act::Text("x".repeat(MAX_WRITTEN * 2)).checked() else {
        panic!("a long text is cut, not dropped");
    };
    assert!(long.len() <= MAX_WRITTEN);
}
