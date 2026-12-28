// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the games report of the phone, checked: what the game can do, how the player holds the
//! phone, and what they did in it. A report counts only within [`REPORTS_PER_SECOND`] for its
//! player, and an app's only for an app that player has and a row, album or photo it shows.

use std::time::{Duration, Instant};

use romevi_session::phone::{self, Event, Kind, REPORTS_PER_SECOND, Screen, Support, Target};
use serde_json::{Value, json};

use super::{EntryFired, Part, PartFired, Phone, Registry, app_of};

/// How far back the reports' rate counts.
const RATE_WINDOW: Duration = Duration::from_secs(1);

/// What resources are to hear. Rows, albums and photos count from 0 here and from 1 in scripts;
/// every hook names the player first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Fired {
    Opened {
        app: u32,
        player: u64,
    },
    Closed {
        app: u32,
        player: u64,
    },
    Back {
        app: u32,
        player: u64,
    },
    Selected {
        app: u32,
        player: u64,
        row: u32,
        list: bool,
    },
    Highlighted {
        app: u32,
        player: u64,
        row: u32,
        list: bool,
    },
    Album {
        app: u32,
        player: u64,
        album: u32,
    },
    Photo {
        app: u32,
        player: u64,
        album: u32,
        photo: u32,
    },
    /// A stock app opened, or a part's app (by its stock app's word).
    Stock {
        player: u64,
        app: String,
    },
    StockClosed {
        player: u64,
        app: String,
    },
    State {
        player: u64,
        state: &'static str,
        before: &'static str,
    },
    PhoneOpened {
        player: u64,
    },
    PhoneClosed {
        player: u64,
    },
    /// What a player did in a part the server fills.
    Part(PartFired),
    /// What they did with a resource's entry, or in a list app.
    Entry(EntryFired),
}

impl Fired {
    /// The hook's id and its arguments.
    pub(crate) fn hook(&self) -> (&'static str, Vec<Value>) {
        let one = |n: &u32| json!(n + 1);
        match self {
            Fired::Opened { app, player } => ("Phone.OnAppOpened", vec![json!(player), json!(app)]),
            Fired::Stock { player, app } => ("Phone.OnAppOpened", vec![json!(player), json!(app)]),
            Fired::Closed { app, player } => ("Phone.OnAppClosed", vec![json!(player), json!(app)]),
            Fired::StockClosed { player, app } => {
                ("Phone.OnAppClosed", vec![json!(player), json!(app)])
            }
            Fired::Back { app, player } => ("Phone.OnBack", vec![json!(player), json!(app)]),
            Fired::Selected {
                app,
                player,
                row,
                list,
            } => (
                "Phone.OnRowSelected",
                vec![json!(player), json!(app), one(row), json!(list)],
            ),
            Fired::Highlighted {
                app,
                player,
                row,
                list,
            } => (
                "Phone.OnRowHighlighted",
                vec![json!(player), json!(app), one(row), json!(list)],
            ),
            Fired::Album { app, player, album } => (
                "Phone.OnAlbumOpened",
                vec![json!(player), json!(app), one(album)],
            ),
            Fired::Photo {
                app,
                player,
                album,
                photo,
            } => (
                "Phone.OnPhotoSelected",
                vec![json!(player), json!(app), one(album), one(photo)],
            ),
            Fired::State {
                player,
                state,
                before,
            } => (
                "Phone.OnStateChanged",
                vec![json!(player), json!(state), json!(before)],
            ),
            Fired::PhoneOpened { player } => ("Phone.OnOpened", vec![json!(player)]),
            Fired::PhoneClosed { player } => ("Phone.OnClosed", vec![json!(player)]),
            Fired::Part(part) => part.hook(),
            Fired::Entry(entry) => entry.hook(),
        }
    }
}

/// Whether one more report of `phone` counts at `now`.
pub(super) fn within_rate(phone: &mut Phone, now: Instant) -> bool {
    while phone
        .reports
        .front()
        .is_some_and(|at| now.saturating_duration_since(*at) >= RATE_WINDOW)
    {
        phone.reports.pop_front();
    }
    if phone.reports.len() >= REPORTS_PER_SECOND {
        return false;
    }
    phone.reports.push_back(now);
    true
}

/// Whether `index` is below `length`.
fn shows(index: u32, length: usize) -> bool {
    usize::try_from(index).is_ok_and(|index| index < length)
}

impl Registry {
    /// What `player`'s game said it can do.
    pub(crate) fn support(&mut self, player: u64, support: Support) {
        if let Some(phone) = self.phones.get_mut(&player) {
            phone.support = Some(support);
        }
    }

    /// How `player` holds their phone now. A change from a known state is heard.
    pub(crate) fn reported_state(&mut self, player: u64, state: i32, now: Instant) {
        let Some(phone) = self.phones.get_mut(&player) else {
            return;
        };
        if phone.state == Some(state) || !within_rate(phone, now) {
            return;
        }
        let before = phone.state.replace(state);
        if let Some(before) = before {
            let (now_word, before_word) = (phone::state_word(state), phone::state_word(before));
            if now_word != before_word {
                self.fired.push(Fired::State {
                    player,
                    state: now_word,
                    before: before_word,
                });
            }
            if before == phone::AWAY && state != phone::AWAY {
                self.fired.push(Fired::PhoneOpened { player });
            } else if before != phone::AWAY && state == phone::AWAY {
                self.fired.push(Fired::PhoneClosed { player });
            }
        }
    }

    /// What `player` did in their phone.
    pub(crate) fn event(&mut self, player: u64, event: Event, now: Instant) {
        let Some(phone) = self.phones.get_mut(&player) else {
            return;
        };
        if !within_rate(phone, now) {
            return;
        }
        let mut fired = Vec::new();
        // Another app opening closes the one open before.
        if event.kind == Kind::Opened
            && let Some(before) = phone.open.take()
            && before != event.app
        {
            fired.extend(closed(phone, player, before));
        }
        match event.app {
            Target::Stock(word) if event.kind == Kind::Opened && phone::is_stock(&word) => {
                phone.open = Some(Target::Stock(word.clone()));
                fired.push(Fired::Stock { player, app: word });
            }
            Target::Stock(_) => {}
            Target::App(tile) if let Some(app) = phone.list_app(tile) => {
                fired.extend(phone.list_event(player, tile, app, &event));
            }
            Target::App(app) => match phone.part_of(app) {
                Some(part) => fired.extend(part_event(phone, player, part, app, &event)),
                None => fired.extend(app_event(phone, player, app, &event)),
            },
        }
        self.fired.extend(fired);
    }
}

/// The app `target` closed, as resources hear it.
fn closed(phone: &mut Phone, player: u64, target: Target) -> Option<Fired> {
    match target {
        Target::Stock(app) => Some(Fired::StockClosed { player, app }),
        Target::App(tile) if let Some(app) = phone.list_app(tile) => {
            Some(phone.list_closed(player, tile, app))
        }
        Target::App(app) => match phone.part_of(app) {
            Some(part) => {
                part_back(phone, part, true);
                Some(Fired::StockClosed {
                    player,
                    app: part.stock().to_owned(),
                })
            }
            None => phone
                .apps
                .iter()
                .any(|owned| owned.id == app)
                .then_some(Fired::Closed { app, player }),
        },
    }
}

fn part_back(phone: &mut Phone, part: Part, closed: bool) {
    match part {
        Part::Contacts => phone.contacts.back(closed),
        Part::Messages => phone.messages.back(closed),
        Part::News => phone.news.back(closed),
        Part::Gallery => {}
    }
}

/// What an event in a part's app is: its views change, and resources hear the part's hooks.
fn part_event(phone: &mut Phone, player: u64, part: Part, app: u32, event: &Event) -> Vec<Fired> {
    let (row, list) = (event.row, event.list);
    match event.kind {
        Kind::Opened => {
            phone.open = Some(Target::App(app));
            vec![Fired::Stock {
                player,
                app: part.stock().to_owned(),
            }]
        }
        Kind::Closed => {
            if phone.open == Some(Target::App(app)) {
                phone.open = None;
            }
            part_back(phone, part, true);
            vec![Fired::StockClosed {
                player,
                app: part.stock().to_owned(),
            }]
        }
        Kind::Back => {
            part_back(phone, part, false);
            Vec::new()
        }
        Kind::Highlighted => Vec::new(),
        Kind::Selected => match part {
            Part::Contacts => phone.contacts.selected(player, row, list),
            Part::Messages => phone.messages.selected(player, row, list),
            Part::News => phone.news.selected(player, row, list),
            Part::Gallery => match event.album {
                Some(album) => phone.gallery.photo(player, album, row),
                None => Vec::new(),
            },
        },
    }
}

/// What an event in `player`'s app `app` is to resources, when it holds.
fn app_event(phone: &mut Phone, player: u64, app: u32, event: &Event) -> Option<Fired> {
    let owned = phone.apps.iter().find(|owned| owned.id == app)?;
    // The screen as the game was sent it: pictures it does not have are not shown.
    let screen = app_of(app, &owned.spec, |name| {
        phone.pictures.wire_name(&owned.resource, name)
    })
    .screen;
    let (row, list) = (event.row, event.list);
    let fired = match (event.kind, &screen) {
        (Kind::Opened, _) => {
            phone.open = Some(Target::App(app));
            Fired::Opened { app, player }
        }
        (Kind::Closed, _) => {
            if phone.open == Some(Target::App(app)) {
                phone.open = None;
            }
            Fired::Closed { app, player }
        }
        (Kind::Back, _) => Fired::Back { app, player },
        (Kind::Selected | Kind::Highlighted, Screen::Settings(rows)) => {
            let length = if list {
                rows.list.len()
            } else {
                rows.rows.len()
            };
            if !shows(row, length) {
                return None;
            }
            if event.kind == Kind::Selected {
                Fired::Selected {
                    app,
                    player,
                    row,
                    list,
                }
            } else {
                Fired::Highlighted {
                    app,
                    player,
                    row,
                    list,
                }
            }
        }
        (Kind::Selected, Screen::Gallery(albums)) => match event.album {
            None if shows(row, albums.len()) => Fired::Album {
                app,
                player,
                album: row,
            },
            Some(album) => {
                let photos = albums.get(usize::try_from(album).ok()?)?.photos.len();
                if !shows(row, photos) {
                    return None;
                }
                Fired::Photo {
                    app,
                    player,
                    album,
                    photo: row,
                }
            }
            None => return None,
        },
        _ => return None,
    };
    Some(fired)
}
