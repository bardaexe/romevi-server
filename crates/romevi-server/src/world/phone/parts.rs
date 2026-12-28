// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The phone's parts the server fills: Contacts and calls here, Messages, News and the Gallery in
//! `stories`. A part with content is an app of the framework's on the player's phone, in place of
//! the stock app's tile: a borrowed list screen (the game's Settings screen, the way every app of
//! a resource is shown) whose texts the server puts together, view by view. The stock screens
//! themselves are not written to yet (needs reading of their rows first, see the docs).
//!
//! A borrowed list screen has a title, a line under it, two rows, a third under a section, and a
//! list page of up to [`MAX_LIST`] rows that the second row opens. A longer list goes a page at a
//! time, its last row [`MORE`].

use romevi_session::phone::{MAX_LIST, MAX_TEXT, Rows};
use serde::{Deserialize, Serialize};

use super::reports::Fired;
use super::{INVALID, LIMIT, Refused};

/// The words of the framework's screens.
pub(crate) const MORE: &str = "More";
pub(crate) const BACK: &str = "Back";
pub(crate) const ALL_CONTACTS: &str = "All contacts";
pub(crate) const ANSWER: &str = "Answer";
pub(crate) const DECLINE: &str = "Decline";
pub(crate) const HANG_UP: &str = "Hang up";
pub(crate) const ACTIONS: &str = "Actions";
/// The title of Contacts when a resource gives none.
pub(crate) const CONTACTS_TITLE: &str = "Contacts";
/// The most contacts a player has.
pub(crate) const MAX_CONTACTS: usize = 64;
/// The most actions a contact offers.
pub(crate) const MAX_ACTIONS: usize = 8;
/// The most characters of an id a resource gives a contact, thread, article or album.
pub(crate) const MAX_ID: usize = 64;

/// `text` cut to what a row holds, on a character's edge; a blank stays a blank.
pub(crate) fn fit(text: &str) -> String {
    let mut end = text.len().min(MAX_TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].chars().filter(|c| !c.is_control()).collect()
}

/// Whether `text` is a name, label or id of at most `most` bytes.
pub(crate) fn named(text: &str, most: usize) -> bool {
    (1..=most).contains(&text.len()) && !text.chars().any(char::is_control)
}

/// The rows a list page shows of `items` at page `page`, and the index of the first.
pub(crate) fn page(items: &[String], page: usize) -> (Vec<String>, usize) {
    if items.len() <= MAX_LIST {
        return (items.to_vec(), 0);
    }
    let per = MAX_LIST - 1;
    let first = (page % items.len().div_ceil(per)) * per;
    let mut rows: Vec<String> = items.iter().skip(first).take(per).cloned().collect();
    rows.push(MORE.to_owned());
    (rows, first)
}

/// What row `row` of a list page of `length` items at page `at` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Picked {
    Item(usize),
    More,
}

pub(crate) fn picked(length: usize, at: usize, row: u32) -> Option<Picked> {
    let row = usize::try_from(row).ok()?;
    if length <= MAX_LIST {
        return (row < length).then_some(Picked::Item(row));
    }
    let per = MAX_LIST - 1;
    let first = (at % length.div_ceil(per)) * per;
    match row {
        row if row == per => Some(Picked::More),
        row if row < per && first + row < length => Some(Picked::Item(first + row)),
        _ => None,
    }
}

/// A screen of two or three rows, with a list page or none.
pub(crate) fn screen(title: &str, subtitle: &str, rows: &[&str], list: Vec<String>) -> Rows {
    Rows {
        title: fit(title),
        subtitle: fit(subtitle),
        rows: rows.iter().map(|row| fit(row)).collect(),
        section: String::new(),
        list: list.iter().map(|row| fit(row)).collect(),
    }
}

/// One thing a contact offers: `call`, `message` or a resource's own word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Action {
    pub id: String,
    pub label: String,
}

/// One contact, as a resource gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Contact {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub actions: Vec<Action>,
}

impl Contact {
    pub(crate) fn checked(&self) -> Result<(), Refused> {
        let actions = self.actions.len() <= MAX_ACTIONS
            && self
                .actions
                .iter()
                .all(|a| named(&a.id, MAX_ID) && named(&a.label, MAX_TEXT));
        if named(&self.id, MAX_ID) && named(&self.name, MAX_TEXT) && actions {
            Ok(())
        } else {
            Err(INVALID)
        }
    }
}

/// A call shown in Contacts: the server's, on the list screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Call {
    pub id: u32,
    pub name: String,
    pub status: String,
    /// Coming in, not answered yet.
    pub ringing: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ContactsView {
    #[default]
    List,
    Actions(usize),
}

/// Contacts: the server's list, and a call when there is one.
#[derive(Clone, Debug, Default)]
pub(crate) struct Contacts {
    pub title: String,
    pub list: Vec<Contact>,
    pub call: Option<Call>,
    page: usize,
    view: ContactsView,
}

impl Contacts {
    /// Whether it shows anything (else the stock tile is as the server's settings say).
    pub(crate) fn active(&self) -> bool {
        !self.list.is_empty() || self.call.is_some()
    }

    pub(crate) fn label(&self) -> String {
        if self.title.is_empty() {
            CONTACTS_TITLE.to_owned()
        } else {
            self.title.clone()
        }
    }

    pub(crate) fn set(&mut self, list: Vec<Contact>) -> Result<(), Refused> {
        if list.len() > MAX_CONTACTS {
            return Err(LIMIT);
        }
        list.iter().try_for_each(Contact::checked)?;
        self.list = list;
        self.page = 0;
        self.view = ContactsView::List;
        Ok(())
    }

    fn names(&self) -> Vec<String> {
        self.list.iter().map(|c| c.name.clone()).collect()
    }

    /// The screen as it is now.
    pub(crate) fn rows(&self) -> Rows {
        let title = self.label();
        if let Some(call) = &self.call {
            let rows = if call.ringing {
                [ANSWER, DECLINE]
            } else {
                [call.status.as_str(), HANG_UP]
            };
            return screen(&call.name, &call.status, &rows, Vec::new());
        }
        match self.view {
            ContactsView::Actions(at) if at < self.list.len() => {
                let contact = &self.list[at];
                let labels: Vec<&str> = contact.actions.iter().map(|a| a.label.as_str()).collect();
                match labels.len() {
                    0 | 1 => screen(
                        &contact.name,
                        "",
                        &[labels.first().copied().unwrap_or(BACK), BACK],
                        Vec::new(),
                    ),
                    2 => screen(&contact.name, "", &[labels[0], labels[1], BACK], Vec::new()),
                    _ => {
                        let all = labels.iter().map(|l| (*l).to_owned()).collect();
                        screen(&contact.name, "", &[labels[0], ACTIONS, BACK], all)
                    }
                }
            }
            _ => {
                let first = self.list.first().map_or(BACK, |c| c.name.as_str());
                screen(
                    &title,
                    "",
                    &[first, ALL_CONTACTS],
                    page(&self.names(), self.page).0,
                )
            }
        }
    }

    /// The player chose row `row` (of the list page when `list`).
    pub(crate) fn selected(&mut self, player: u64, row: u32, list: bool) -> Vec<Fired> {
        if let Some(call) = self.call.clone() {
            return self.call_row(player, &call, row, list);
        }
        match self.view {
            ContactsView::Actions(at) => self.action_row(player, at, row, list),
            ContactsView::List => {
                let chosen = match (list, row) {
                    (false, 0) => Some(Picked::Item(0)),
                    (true, row) => picked(self.list.len(), self.page, row),
                    _ => None,
                };
                match chosen {
                    Some(Picked::More) => {
                        self.page += 1;
                        Vec::new()
                    }
                    Some(Picked::Item(at)) if at < self.list.len() => {
                        if !self.list[at].actions.is_empty() {
                            self.view = ContactsView::Actions(at);
                        }
                        vec![Fired::Part(super::PartFired::ContactSelected {
                            player,
                            contact: self.list[at].id.clone(),
                        })]
                    }
                    _ => Vec::new(),
                }
            }
        }
    }

    fn action_row(&mut self, player: u64, at: usize, row: u32, list: bool) -> Vec<Fired> {
        let Some(contact) = self.list.get(at) else {
            self.view = ContactsView::List;
            return Vec::new();
        };
        let count = contact.actions.len();
        let action = match (list, row) {
            (true, row) => Some(row as usize),
            (false, 0) if count > 0 => Some(0),
            (false, 1) if count == 2 => Some(1),
            _ => None,
        };
        let back = !list && ((row == 1 && count < 2) || row == 2);
        match action.and_then(|i| contact.actions.get(i)) {
            Some(action) => {
                let fired = Fired::Part(super::PartFired::ContactAction {
                    player,
                    contact: contact.id.clone(),
                    action: action.id.clone(),
                });
                self.view = ContactsView::List;
                vec![fired]
            }
            None => {
                if back {
                    self.view = ContactsView::List;
                }
                Vec::new()
            }
        }
    }

    pub(super) fn call_row(
        &mut self,
        player: u64,
        call: &Call,
        row: u32,
        list: bool,
    ) -> Vec<Fired> {
        if list {
            return Vec::new();
        }
        match (call.ringing, row) {
            (true, 0) => {
                if let Some(call) = &mut self.call {
                    call.ringing = false;
                }
                vec![Fired::Part(super::PartFired::CallAnswered {
                    player,
                    call: call.id,
                })]
            }
            (true, 1) | (false, 1) => {
                self.call = None;
                vec![Fired::Part(super::PartFired::CallEnded {
                    player,
                    call: call.id,
                    by: "player",
                })]
            }
            _ => Vec::new(),
        }
    }

    /// The player pressed back, or left the app: the list again.
    pub(crate) fn back(&mut self, closed: bool) {
        self.view = ContactsView::List;
        if closed {
            self.page = 0;
        }
    }
}
