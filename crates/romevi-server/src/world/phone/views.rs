// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a list app shows, view by view: the entries of a tab, one entry opened, a call. The server
//! puts each view together and keeps where the player is in it ([`Place`]); the game draws it and
//! says what the player did, by the numbers the view gave its rows.
//!
//! What a resource put in Contacts, Messages or News with their own functions (`parts`,
//! `stories`) stands in the same list ([`super::former`]), and a call takes Contacts' whole screen.

use std::borrow::Cow;

use romevi_session::phone::apps::{Input, MAX_VIEW_ROWS, Row, RowKind, RowPicture, View};
use romevi_session::phone::{CONTACTS, Target};

use super::entries::Entry;
use super::parts::{ANSWER, DECLINE, HANG_UP, MORE};
use super::{Phone, former};

/// The entries of one view, beside the two rows that turn a long list.
pub(super) const ROOM: usize = MAX_VIEW_ROWS - 2;

/// Rows that are not an entry's, and an entry's options from [`FIRST_OPTION`] on (an open entry's
/// rows only, so they do not meet the entries' numbers).
pub(super) const KEY_MORE: u32 = u32::MAX;
pub(super) const KEY_EARLIER: u32 = u32::MAX - 1;
pub(super) const KEY_DELETE: u32 = u32::MAX - 2;
pub(super) const KEY_BACK: u32 = u32::MAX - 3;
/// The two rows of a call.
pub(super) const KEY_CALL: [u32; 2] = [u32::MAX - 4, u32::MAX - 5];
/// A row of words to read, which nothing answers to.
const KEY_WORDS: u32 = 0;
pub(super) const FIRST_OPTION: u32 = 1;

/// The framework's words in a list app.
const EARLIER: &str = "Earlier";
const DELETE: &str = "Delete";
const NOTHING: &str = "Nothing here yet";
const WRITE: &str = "Message";
const SEND: &str = "Send";

/// Where the player is in the list app that is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    /// The app's number in the setup, and which app it is.
    pub(super) tile: u32,
    pub(super) app: Target,
    pub(super) serial: u32,
    /// The tab, from 0, the part of a long list, and the entry that is open.
    pub(super) tab: u32,
    pub(super) part: usize,
    pub(super) entry: Option<u32>,
}

/// The name of stock app `word` when a list of the server's stands in for it.
pub(super) fn title_of(word: &str) -> &'static str {
    match word {
        "messages" => super::stories::MESSAGES_TITLE,
        "contacts" => super::parts::CONTACTS_TITLE,
        "news" => super::stories::NEWS_TITLE,
        "photos" => "Photos",
        "payments" => "Payments",
        "taxi" => "Taxi",
        "vehicles" => "Vehicles",
        "realestate" => "Real estate",
        "weather" => "Weather",
        "fitness" => "Fitness",
        _ => "App",
    }
}

impl Phone {
    /// Which list app has number `tile`, if one has.
    pub(super) fn list_app(&self, tile: u32) -> Option<Target> {
        let stock = self
            .stock_tiles
            .iter()
            .find(|(word, id)| **id == tile && self.listed(word));
        if let Some((word, _)) = stock {
            return Some(Target::Stock(word.clone()));
        }
        self.apps
            .iter()
            .any(|owned| owned.id == tile && owned.spec.list.is_some())
            .then_some(Target::App(tile))
    }

    /// The title of list app `app`: what a resource called it, or its own name.
    pub(super) fn list_title(&self, app: &Target) -> String {
        match app {
            Target::Stock(word) => match self.stock_titles.get(word) {
                Some((_, title)) => title.clone(),
                None => former::title(self, word).unwrap_or_else(|| title_of(word).to_owned()),
            },
            Target::App(id) => {
                let spec = self.apps.iter().find(|o| o.id == *id).map(|o| &o.spec);
                spec.map_or_else(String::new, |spec| {
                    let title = spec.list.as_ref().map_or("", |list| list.title.as_str());
                    if title.is_empty() { &spec.label } else { title }.to_owned()
                })
            }
        }
    }

    /// Everything list app `app` holds, by their order: the entries, then what the parts hold.
    pub(super) fn held(&self, app: &Target) -> Vec<Cow<'_, Entry>> {
        let mut held: Vec<Cow<'_, Entry>> = self
            .entries
            .iter()
            .filter(|entry| entry.app == *app)
            .map(Cow::Borrowed)
            .collect();
        if let Target::Stock(word) = app {
            held.extend(former::entries(self, word).into_iter().map(Cow::Owned));
        }
        held.sort_by_key(|entry| entry.spec.order);
        held
    }

    /// What the player sees in `place`, with at most `room` entries at once.
    pub(super) fn view(&self, place: &Place, room: usize) -> View {
        if place.app == Target::Stock(CONTACTS.to_owned())
            && let Some(call) = self.call_view(place)
        {
            return call;
        }
        let held = self.held(&place.app);
        let open = place
            .entry
            .and_then(|token| held.iter().find(|e| e.token == token && e.seen()));
        match open {
            Some(entry) => self.entry_view(place, entry, room),
            None => self.list_view(place, &held, room),
        }
    }

    fn call_view(&self, place: &Place) -> Option<View> {
        let call = self.contacts.call.as_ref()?;
        let choice = |key: u32, label: &str| Row {
            key,
            label: label.to_owned(),
            ..Row::default()
        };
        let status = Row {
            key: KEY_WORDS,
            kind: RowKind::Text,
            text: call.status.clone(),
            ..Row::default()
        };
        let rows = if call.ringing {
            vec![
                status,
                choice(KEY_CALL[0], ANSWER),
                choice(KEY_CALL[1], DECLINE),
            ]
        } else {
            vec![status, choice(KEY_CALL[1], HANG_UP)]
        };
        Some(View {
            app: place.tile,
            serial: place.serial,
            title: call.name.clone(),
            rows,
            ..View::default()
        })
    }

    fn list_view(&self, place: &Place, held: &[Cow<'_, Entry>], room: usize) -> View {
        let list = match &place.app {
            Target::App(id) => self
                .apps
                .iter()
                .find(|owned| owned.id == *id)
                .and_then(|owned| owned.spec.list.clone())
                .unwrap_or_default(),
            Target::Stock(_) => super::ListSpec::default(),
        };
        let tabbed = !list.tabs.is_empty();
        let seen: Vec<&Entry> = held
            .iter()
            .map(AsRef::as_ref)
            .filter(|e: &&Entry| e.seen())
            .filter(|e| !tabbed || e.spec.tab == 0 || e.spec.tab == place.tab + 1)
            .collect();
        let first = (place.part * room).min(seen.len().saturating_sub(1) / room * room);
        let mut rows = Vec::new();
        if first > 0 {
            rows.push(turning(KEY_EARLIER, EARLIER));
        }
        rows.extend(seen.iter().skip(first).take(room).map(|e| self.row(e)));
        if first + room < seen.len() {
            rows.push(turning(KEY_MORE, MORE));
        }
        View {
            app: place.tile,
            serial: place.serial,
            title: self.list_title(&place.app),
            back: false,
            tabs: list.tabs,
            tab: place.tab,
            rows,
            input: list.input.map(|input| Input {
                hint: input.hint,
                button: input.button,
            }),
            empty: if list.empty.is_empty() {
                NOTHING.to_owned()
            } else {
                list.empty
            },
        }
    }

    fn row(&self, entry: &Entry) -> Row {
        let spec = &entry.spec;
        let last = spec.messages.last().map(|line| line.text.clone());
        Row {
            key: entry.token,
            kind: RowKind::Choice,
            label: spec.label.clone(),
            text: if spec.text.is_empty() {
                last.unwrap_or_default()
            } else {
                spec.text.clone()
            },
            note: spec.note.clone(),
            picture: self.row_picture(entry),
            button: spec.button.clone(),
            dot: spec.dot,
            disabled: spec.disabled,
        }
    }

    fn row_picture(&self, entry: &Entry) -> Option<RowPicture> {
        let name = entry.spec.picture.as_ref()?;
        if entry.spec.file {
            return Some(RowPicture::File {
                resource: entry.resource.clone(),
                path: name.clone(),
            });
        }
        self.pictures
            .wire_name(&entry.resource, name)
            .map(RowPicture::Named)
    }

    /// One entry opened: its words, its messages, its options, and a line to write in.
    fn entry_view(&self, place: &Place, entry: &Entry, room: usize) -> View {
        let spec = &entry.spec;
        let mut rows = Vec::new();
        let picture = self.row_picture(entry);
        if picture.is_some() || !spec.text.is_empty() {
            rows.push(Row {
                key: KEY_WORDS,
                kind: RowKind::Text,
                text: spec.text.clone(),
                note: spec.note.clone(),
                picture,
                ..Row::default()
            });
        }
        if !spec.body.is_empty() {
            rows.push(Row {
                key: KEY_WORDS,
                kind: RowKind::Text,
                text: spec.body.clone(),
                ..Row::default()
            });
        }
        let kept = room.saturating_sub(rows.len() + spec.options.len() + 1);
        let skipped = spec.messages.len().saturating_sub(kept);
        rows.extend(spec.messages.iter().skip(skipped).map(|line| Row {
            key: KEY_WORDS,
            kind: if line.mine {
                RowKind::Mine
            } else {
                RowKind::Theirs
            },
            text: line.text.clone(),
            note: line.note.clone(),
            ..Row::default()
        }));
        let options = spec.options.iter().enumerate();
        rows.extend(
            options
                .filter(|(at, _)| entry.option_seen(*at))
                .map(|(at, option)| Row {
                    key: FIRST_OPTION + at as u32,
                    label: option.label.clone(),
                    text: option.text.clone(),
                    disabled: option.disabled,
                    ..Row::default()
                }),
        );
        if spec.delete {
            rows.push(turning(KEY_DELETE, DELETE));
        }
        View {
            app: place.tile,
            serial: place.serial,
            title: spec.label.clone(),
            back: true,
            rows,
            input: spec.write.then(|| Input {
                hint: WRITE.to_owned(),
                button: SEND.to_owned(),
            }),
            ..View::default()
        }
    }

    /// The view the game is shown now, if a list app is open.
    pub(super) fn view_now(&self) -> Option<View> {
        let place = self.place.as_ref()?;
        Some(self.view(place, ROOM))
    }
}

/// A row of the framework's own words.
fn turning(key: u32, label: &str) -> Row {
    Row {
        key,
        label: label.to_owned(),
        ..Row::default()
    }
}
