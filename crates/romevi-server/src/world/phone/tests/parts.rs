// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The parts the server fills in place of stock apps: Contacts and its call, Messages, News and
//! the Gallery.

use romevi_session::phone::Screen;

use super::super::parts::{Action, MORE, Picked, page, picked};
use super::*;

#[test]
fn a_long_list_goes_a_page_at_a_time() {
    let items: Vec<String> = (0..25).map(|i| i.to_string()).collect();
    let (rows, first) = page(&items, 1);
    assert_eq!(
        (rows.len(), first, rows.last().unwrap().as_str()),
        (11, 10, MORE)
    );
    assert_eq!(picked(25, 1, 0), Some(Picked::Item(10)));
    assert_eq!(picked(25, 1, 10), Some(Picked::More));
    assert_eq!(picked(25, 2, 5), None, "the last page has five");
    assert_eq!(picked(3, 0, 2), Some(Picked::Item(2)));
    assert_eq!(page(&items[..3], 4).0.len(), 3);
}

fn contacts_app(registry: &mut Registry) -> u32 {
    let setup = sent(registry).unwrap();
    assert!(
        setup.hidden.contains(&"contacts".to_owned()),
        "the stock tile gives way"
    );
    setup.apps[0].id
}

#[test]
fn contacts_show_their_actions_and_report_ids() {
    let mut registry = registry();
    let call = Action {
        id: "call".into(),
        label: "Call".into(),
    };
    let list = vec![
        Contact {
            id: "boss".into(),
            name: "Boss".into(),
            actions: vec![call],
        },
        Contact {
            id: "taxi".into(),
            name: "Taxi".into(),
            actions: vec![],
        },
    ];
    registry.set_contacts(PLAYER, "r", None, list).unwrap();
    let app = contacts_app(&mut registry);
    let now = Instant::now();
    registry.event(PLAYER, event(Kind::Opened, Target::App(app), 0, false), now);
    registry.event(
        PLAYER,
        event(Kind::Selected, Target::App(app), 1, true),
        now,
    );
    registry.event(
        PLAYER,
        event(Kind::Selected, Target::App(app), 0, true),
        now,
    );
    let Some(Screen::Settings(shown)) = sent(&mut registry).map(|s| s.apps[0].screen.clone())
    else {
        panic!("the actions of Boss")
    };
    assert_eq!(
        (shown.title.as_str(), shown.rows[0].as_str()),
        ("Boss", "Call")
    );
    registry.event(
        PLAYER,
        event(Kind::Selected, Target::App(app), 0, false),
        now,
    );
    assert_eq!(
        registry.take_fired(),
        vec![
            Fired::Stock {
                player: PLAYER,
                app: "contacts".into()
            },
            Fired::Part(PartFired::ContactSelected {
                player: PLAYER,
                contact: "taxi".into()
            }),
            Fired::Part(PartFired::ContactSelected {
                player: PLAYER,
                contact: "boss".into()
            }),
            Fired::Part(PartFired::ContactAction {
                player: PLAYER,
                contact: "boss".into(),
                action: "call".into()
            }),
        ]
    );
    registry.clear_part(PLAYER, Part::Contacts).unwrap();
    let emptied = sent(&mut registry).unwrap();
    let contacts = emptied.apps.iter().find(|a| a.id == app).unwrap();
    let Screen::Settings(shown) = &contacts.screen else {
        panic!()
    };
    assert_eq!(shown.rows[0], "No contacts yet");
}

#[test]
fn a_call_rings_is_answered_and_hung_up() {
    let mut registry = registry();
    let call = registry
        .start_call(PLAYER, "r", "Boss".into(), "Incoming".into(), true)
        .unwrap();
    let app = contacts_app(&mut registry);
    let now = Instant::now();
    registry.event(
        PLAYER,
        event(Kind::Selected, Target::App(app), 0, false),
        now,
    );
    registry.event(
        PLAYER,
        event(Kind::Selected, Target::App(app), 1, false),
        now,
    );
    assert_eq!(
        registry.take_fired(),
        vec![
            Fired::Part(PartFired::CallAnswered {
                player: PLAYER,
                call
            }),
            Fired::Part(PartFired::CallEnded {
                player: PLAYER,
                call,
                by: "player"
            }),
        ]
    );
    let again = registry
        .start_call(PLAYER, "r", "Taxi".into(), "Calling".into(), false)
        .unwrap();
    assert!(registry.call_status(PLAYER, again, "Connected".into()));
    assert!(registry.end_call(PLAYER, again));
    assert!(!registry.end_call(PLAYER, again));
}

#[test]
fn messages_open_threads_and_send_replies() {
    let mut registry = registry();
    let chat = Thread {
        id: "boss".into(),
        title: "Boss".into(),
        ..Thread::default()
    };
    registry.set_threads(PLAYER, "r", None, vec![chat]).unwrap();
    registry
        .push_message(
            PLAYER,
            "r",
            "boss",
            Message {
                me: false,
                text: "Ready?".into(),
            },
        )
        .unwrap();
    registry
        .set_messages(
            PLAYER,
            "r",
            "boss",
            None,
            Some(vec!["Yes".into(), "No".into()]),
        )
        .unwrap();
    let setup = sent(&mut registry).unwrap();
    let app = setup.apps[0].id;
    assert!(
        setup.apps[0].badge,
        "an unread message puts a dot on the tile"
    );
    let now = Instant::now();
    for (row, list) in [(0, false), (0, false), (1, true)] {
        registry.event(
            PLAYER,
            event(Kind::Selected, Target::App(app), row, list),
            now,
        );
    }
    assert_eq!(
        registry.take_fired(),
        vec![
            Fired::Part(PartFired::ThreadOpened {
                player: PLAYER,
                chat: "boss".into()
            }),
            Fired::Part(PartFired::Reply {
                player: PLAYER,
                chat: "boss".into(),
                index: 1,
                text: "No".into()
            }),
        ]
    );
    assert!(!sent(&mut registry).unwrap().apps[0].badge, "opened: read");
}

#[test]
fn news_and_the_gallery_take_their_stock_apps_places() {
    let mut registry = registry();
    let article = Article {
        id: "race".into(),
        headline: "Race tonight".into(),
        ..Article::default()
    };
    registry.set_news(PLAYER, "r", None, vec![article]).unwrap();
    registry
        .set_picture(true, PLAYER, "r", "car", &png(8))
        .unwrap();
    let album = GalleryAlbum {
        id: "cars".into(),
        title: "Cars".into(),
        pictures: vec!["car".into(), "none".into()],
    };
    registry
        .set_gallery(PLAYER, "r", Some("Lot".into()), vec![album])
        .unwrap();
    let setup = sent(&mut registry).unwrap();
    assert!(
        setup.hidden.contains(&"news".to_owned()) && setup.hidden.contains(&"gallery".to_owned())
    );
    let gallery = setup.apps.iter().find(|a| a.label == "Lot").unwrap();
    let Screen::Gallery(albums) = &gallery.screen else {
        panic!()
    };
    assert_eq!(albums[0].photos.len(), 1, "a picture never set is left out");
    let news = setup.apps.iter().find(|a| a.label == "News").unwrap().id;
    let now = Instant::now();
    registry.event(
        PLAYER,
        event(Kind::Selected, Target::App(news), 0, false),
        now,
    );
    let mut photo = event(Kind::Selected, Target::App(gallery.id), 0, false);
    photo.album = Some(0);
    registry.event(PLAYER, photo, now);
    assert_eq!(
        registry.take_fired(),
        vec![
            Fired::Part(PartFired::Article {
                player: PLAYER,
                article: "race".into()
            }),
            Fired::Part(PartFired::GalleryPicture {
                player: PLAYER,
                album: "cars".into(),
                index: 0
            }),
        ]
    );
}
