// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's words for the phone as the game takes them, and the game's events as the server
//! reads them: a stock app by ROME VI's word for it, an app of a resource by its server id.

use romevi_game::phone::{self as game, STOCK_APPS};
use romevi_session::phone::{
    self as wire, CONTACTS, Event, Icon, Kind, STOCK_APPS as STOCK_WORDS, Screen, Setup, Target,
};

/// The game's tile id of a stock app's word.
pub(super) fn stock_id(word: &str) -> Option<u32> {
    STOCK_WORDS
        .iter()
        .position(|known| *known == word)
        .and_then(|at| STOCK_APPS.get(at).copied())
}

/// ROME VI's word for a stock app's tile id.
pub(super) fn stock_word(id: u32) -> Option<&'static str> {
    STOCK_APPS
        .iter()
        .position(|known| *known == id)
        .and_then(|at| STOCK_WORDS.get(at).copied())
}

fn screen(app: &wire::App) -> game::Screen {
    match &app.screen {
        Screen::None => game::Screen::None,
        Screen::Settings(rows) => game::Screen::Settings {
            // The head names the app when the resource gives it no title.
            title: if rows.title.is_empty() {
                app.label.clone()
            } else {
                rows.title.clone()
            },
            subtitle: rows.subtitle.clone(),
            rows: rows.rows.clone(),
            section: rows.section.clone(),
            list: rows.list.clone(),
        },
        Screen::Gallery(albums) => game::Screen::Gallery {
            head: app.label.clone(),
            albums: albums
                .iter()
                .map(|album| game::Album {
                    title: album.title.clone(),
                    cover: album.cover.as_deref().map_or(0, game::picture_key),
                    photos: album
                        .photos
                        .iter()
                        .map(|name| game::picture_key(name))
                        .collect(),
                })
                .collect(),
        },
    }
}

/// Stock app ids of `words`; unknown words are left out.
fn ids(words: &[String]) -> Vec<u32> {
    words.iter().filter_map(|word| stock_id(word)).collect()
}

/// The game's form of a setup. Contacts is hidden unless the setup hides or takes it, or
/// `contacts_open` (the developer switch for the Contacts diagnostic) leaves it to the game.
pub(super) fn setup(setup: &Setup, contacts_open: bool) -> game::Setup {
    let apps = setup
        .apps
        .iter()
        .map(|app| game::App {
            key: app.id,
            words: app.label.clone(),
            icon_of: match &app.icon {
                Some(Icon::Stock(word)) => stock_id(word).unwrap_or(0),
                _ => 0,
            },
            picture: match &app.icon {
                Some(Icon::Picture(name)) => game::picture_key(name),
                _ => 0,
            },
            dot: app.badge,
            screen: screen(app),
        })
        .collect();
    let (mut hidden, mut taken) = (ids(&setup.hidden), ids(&setup.taken));
    if let Some(contacts) = stock_id(CONTACTS) {
        if contacts_open {
            hidden.retain(|id| *id != contacts);
            taken.retain(|id| *id != contacts);
        } else if !hidden.contains(&contacts) && !taken.contains(&contacts) {
            hidden.push(contacts);
        }
    }
    game::Setup {
        apps,
        hidden,
        taken,
        badges: ids(&setup.badges),
        disabled: ids(&setup.disabled),
    }
}

/// The stock phone under a page on its screen (`dui:SetOnPhone`): every stock app the setup
/// does not hide is taken, but the one the page keeps there (`kept`, `dui:SetPhoneApp`), and the
/// resources' apps open nothing, so an app the player cannot see does not open. What the player
/// does in it is still reported.
pub(super) fn under_page(setup: &Setup, kept: Option<&str>) -> Setup {
    let mut held = setup.clone();
    for app in &mut held.apps {
        app.screen = Screen::None;
    }
    held.taken = STOCK_WORDS
        .iter()
        .filter(|word| !setup.hidden.iter().any(|hidden| hidden == *word))
        .filter(|word| Some(**word) != kept)
        .map(|word| (*word).to_owned())
        .collect();
    held
}

/// The server's form of a game event.
pub(super) fn event(event: &game::Event) -> Option<Event> {
    let app = if event.key != 0 {
        Target::App(event.key)
    } else {
        Target::Stock(stock_word(event.stock)?.to_owned())
    };
    let kind = match event.kind {
        game::Kind::Opened => Kind::Opened,
        game::Kind::Selected => Kind::Selected,
        game::Kind::Highlighted => Kind::Highlighted,
        game::Kind::Back => Kind::Back,
        game::Kind::Closed => Kind::Closed,
    };
    Some(Event {
        kind,
        app,
        row: event.row,
        list: event.list,
        album: event.album,
    })
}
