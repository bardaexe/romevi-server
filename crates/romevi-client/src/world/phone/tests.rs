// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::convert;
use romevi_game::phone as game;
use romevi_session::phone::{self as wire, Album, App, Icon, Rows, Screen, Setup, Target};

fn bank() -> App {
    App {
        id: 3,
        label: "Bank".into(),
        icon: Some(Icon::Picture("bank.icon".into())),
        screen: Screen::Settings(Rows {
            title: String::new(),
            subtitle: "Balance".into(),
            rows: vec!["Deposit".into(), "Transfers".into()],
            section: String::new(),
            list: vec!["To Anna".into()],
        }),
        badge: true,
    }
}

#[test]
fn every_stock_word_names_one_tile_and_back() {
    assert_eq!(wire::STOCK_APPS.len(), game::STOCK_APPS.len());
    for word in wire::STOCK_APPS {
        let id = convert::stock_id(word).unwrap();
        assert_eq!(convert::stock_word(id), Some(word));
    }
    assert_eq!(convert::stock_id(wire::SETTINGS), Some(game::SETTINGS));
    assert_eq!(convert::stock_id(wire::GALLERY), Some(game::GALLERY));
    assert_eq!(convert::stock_id("calculator"), None);
}

#[test]
fn a_setup_becomes_the_game_s_with_contacts_never_left_to_the_game() {
    let setup = Setup {
        apps: vec![bank()],
        hidden: vec!["news".into()],
        taken: vec!["camera".into()],
        badges: vec!["messages".into()],
        disabled: vec!["video".into()],
    };
    let game = convert::setup(&setup, false);
    let id = |word| convert::stock_id(word).unwrap();
    assert_eq!(game.hidden, vec![id("news"), id(wire::CONTACTS)]);
    assert_eq!(game.taken, vec![id("camera")]);
    assert_eq!(
        (game.badges, game.disabled),
        (vec![id("messages")], vec![id("video")])
    );
    let app = &game.apps[0];
    assert_eq!((app.key, app.words.as_str(), app.dot), (3, "Bank", true));
    assert_eq!(app.picture, game::picture_key("bank.icon"));
    // A Settings screen without a title is headed by the app's name.
    let game::Screen::Settings { title, list, .. } = &app.screen else {
        panic!("not a Settings screen")
    };
    assert_eq!((title.as_str(), list.len()), ("Bank", 1));
    // Taken by the server, it stays taken; the diagnostic switch leaves it to the game.
    let taken = Setup {
        taken: vec!["contacts".into()],
        ..Setup::default()
    };
    let game = convert::setup(&taken, false);
    assert_eq!((game.hidden.len(), game.taken), (0, vec![id("contacts")]));
    let open = convert::setup(&taken, true);
    assert!(open.hidden.is_empty() && open.taken.is_empty());
}

#[test]
fn a_gallery_names_its_pictures_by_key() {
    let mut photos = bank();
    photos.screen = Screen::Gallery(vec![Album {
        title: "Holiday".into(),
        cover: None,
        photos: vec!["res.one".into(), "res.two".into()],
    }]);
    let game = convert::setup(
        &Setup {
            apps: vec![photos],
            ..Setup::default()
        },
        false,
    );
    let game::Screen::Gallery { head, albums } = &game.apps[0].screen else {
        panic!("not a Gallery")
    };
    assert_eq!(head, "Bank");
    assert_eq!(albums[0].cover, 0, "the first photo covers it");
    assert_eq!(
        albums[0].photos,
        vec![game::picture_key("res.one"), game::picture_key("res.two")]
    );
}

#[test]
fn game_events_name_a_stock_app_by_word_and_ours_by_id() {
    let ours = game::Event {
        kind: game::Kind::Selected,
        stock: 0,
        key: 3,
        row: 2,
        list: false,
        album: None,
    };
    let event = convert::event(&ours).unwrap();
    assert_eq!(
        (event.kind, event.app, event.row),
        (wire::Kind::Selected, Target::App(3), 2)
    );
    let camera = game::Event {
        kind: game::Kind::Opened,
        stock: convert::stock_id("camera").unwrap(),
        key: 0,
        row: 0,
        list: false,
        album: None,
    };
    assert_eq!(
        convert::event(&camera).unwrap().app,
        Target::Stock("camera".into())
    );
    let unknown = game::Event {
        stock: 0x1234_5678,
        ..camera
    };
    assert!(convert::event(&unknown).is_none());
}

#[test]
fn the_phone_under_a_page_opens_none_of_its_apps() {
    let setup = Setup {
        apps: vec![bank()],
        hidden: vec!["news".into()],
        ..Setup::default()
    };
    let held = convert::under_page(&setup, None);
    assert_eq!(
        held.apps[0].screen,
        Screen::None,
        "a resource's app opens nothing"
    );
    assert_eq!(held.apps[0].label, setup.apps[0].label);
    assert_eq!(held.hidden, setup.hidden);
    assert_eq!(held.taken.len(), wire::STOCK_APPS.len() - 1);
    assert!(
        !held.taken.contains(&"news".to_owned()),
        "a hidden app stays hidden"
    );
    assert!(game::STOCK_APPS.len() == wire::STOCK_APPS.len());
    // The app the page keeps under it is not taken: its launch may open it.
    let kept = convert::under_page(&setup, Some("camera"));
    assert_eq!(kept.taken.len(), wire::STOCK_APPS.len() - 2);
    assert!(!kept.taken.contains(&"camera".to_owned()));
}

#[test]
fn the_next_session_hears_again_of_the_phone() {
    super::with(|state| (state.support_sent, state.told) = (true, Some(1)));
    super::clear();
    assert!(super::with(
        |state| !state.support_sent && state.told.is_none()
    ));
}
