// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resources' pages as tabs of the game's Settings screen, without the game: which page is in
//! which tab, the pages opened over it, what the player pressed, and what the server is told. What
//! a tab looks like is `view`; the game is behind [`Menu`].

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use romevi_game::ui::pause::model::{TABS, View};
use romevi_game::ui::pause::pages::{Event, Screen};
use romevi_session::gameui::Closed;
use romevi_session::gameui::pause::{self as wire, Page, RowKind};
use romevi_session::packet::{ToClient, ToServer};

use super::view::{Forms, Meaning, gone, view};

/// The shortest time between two builds of the tab on screen.
const BUILD_GAP: Duration = Duration::from_millis(250);
/// The versions of a tab whose rows are remembered: what the player pressed may be on one the
/// game has not built over yet.
const REMEMBERED: usize = 8;
/// The most pages kept. A server sends the pages of four entries and the ones opened from rows.
const MOST_PAGES: usize = 256;

/// The game's side of the tabs.
pub(super) trait Menu {
    /// What `tab` shows from now on: its version.
    fn write(&mut self, tab: usize, view: &View) -> u32;
    /// The tabs of the next opening of Settings.
    fn show(&mut self, tabs: &[usize]);
    /// Build the tab on screen again.
    fn rebuild(&mut self);
    /// Close the pause menu.
    fn close(&mut self);
}

/// A version of a tab: the page it showed, by its serial, and what each row was.
struct Version {
    version: u32,
    page: u32,
    serial: u32,
    rows: Vec<Meaning>,
}

/// One of our tabs.
#[derive(Default)]
struct Tab {
    /// The page of an entry it is for.
    page: Option<u32>,
    /// The pages opened over it from a row, the one on top last.
    over: Vec<u32>,
    /// Its page went while the tab was on screen: it says so until the player leaves it.
    gone: bool,
    /// What it shows is not written yet.
    stale: bool,
    versions: VecDeque<Version>,
}

impl Tab {
    /// The page it shows.
    fn top(&self) -> Option<u32> {
        self.over.last().copied().or(self.page)
    }
}

/// Every page of the server's, in its tab.
#[derive(Default)]
pub(super) struct Tabs {
    pages: BTreeMap<u32, Page>,
    /// The entries' pages, in the order of their tabs.
    order: Vec<u32>,
    tabs: [Tab; TABS],
    /// The tabs of the next opening have to be told to the game.
    reorder: bool,
    /// The tab on screen.
    open: Option<usize>,
    /// The tab the server closed, while the menu still goes away.
    leaving: Option<usize>,
    built: Option<Instant>,
    forms: Forms,
}

impl Tabs {
    /// Whether there is anything to show, or something to take away.
    pub fn idle(&self) -> bool {
        self.order.is_empty() && !self.reorder && self.open.is_none()
    }

    /// Take a packet of the server's.
    pub fn receive(&mut self, packet: ToClient, menu: &mut impl Menu, out: &mut Vec<ToServer>) {
        match packet {
            ToClient::UiPauseEntries { entries, .. } => self.entries(&entries),
            ToClient::UiPausePage(page) => self.page(page, out),
            ToClient::UiPauseForget { page } => self.forget(page),
            ToClient::UiPauseClose { page } => self.close(page, menu),
            _ => {}
        }
    }

    fn entries(&mut self, entries: &[wire::Entry]) {
        self.order.clear();
        for page in entries.iter().flat_map(|entry| &entry.pages) {
            if self.order.len() < TABS && !self.order.contains(page) {
                self.order.push(*page);
            }
        }
        for number in 0..TABS {
            let lost = self.tabs[number]
                .page
                .is_some_and(|page| !self.order.contains(&page));
            if lost {
                self.lose(number);
            }
        }
        self.reorder = true;
    }

    /// Tab `number` has no page any more.
    fn lose(&mut self, number: usize) {
        let tab = &mut self.tabs[number];
        for page in tab.over.drain(..).chain(tab.page.take()) {
            if !self.order.contains(&page) {
                self.pages.remove(&page);
            }
        }
        // Off screen it is free for another page at once.
        tab.gone = self.open == Some(number);
        tab.stale = tab.gone;
    }

    fn page(&mut self, page: Page, out: &mut Vec<ToServer>) {
        let (id, serial, within) = (page.page, page.serial, page.tab);
        if self.pages.len() >= MOST_PAGES && !self.pages.contains_key(&id) {
            return;
        }
        self.pages.insert(id, page);
        if let Some(number) = within.and_then(|page| self.tab_of(page)) {
            let shown = self.open == Some(number);
            let tab = &mut self.tabs[number];
            // Only over a tab the player still has on screen.
            if shown && !tab.over.contains(&id) {
                tab.over.push(id);
                out.push(ToServer::UiPauseOpened { page: id, serial });
            } else if !shown {
                self.pages.remove(&id);
                return;
            }
        }
        for tab in &mut self.tabs {
            tab.stale |= tab.top() == Some(id);
        }
        // One of an entry that was named before it came.
        self.reorder |= self.order.contains(&id) && self.tab_of(id).is_none();
    }

    fn tab_of(&self, page: u32) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.page == Some(page))
    }

    fn forget(&mut self, page: u32) {
        self.pages.remove(&page);
        for number in 0..TABS {
            let tab = &mut self.tabs[number];
            if tab.page == Some(page) {
                self.lose(number);
            } else if let Some(at) = tab.over.iter().position(|over| *over == page) {
                tab.over.truncate(at);
                tab.stale = true;
            }
        }
    }

    /// The server closed `page`: the one under it is shown again, or the menu is left.
    fn close(&mut self, page: u32, menu: &mut impl Menu) {
        let Some(open) = self.open else { return };
        let tab = &mut self.tabs[open];
        if let Some(at) = tab.over.iter().position(|over| *over == page) {
            tab.over.truncate(at);
            tab.stale = true;
        } else if tab.page == Some(page) {
            tab.over.clear();
            tab.stale = true;
            // The server knows it closed: leaving it is not told again.
            self.open = None;
            self.leaving = Some(open);
            menu.close();
        }
    }

    /// Where the player is now: pages that came on screen or left it are told to the server.
    pub fn on_screen(&mut self, screen: Screen, out: &mut Vec<ToServer>) {
        let now = match screen {
            Screen::Ours(tab) if tab < TABS => Some(tab),
            _ => None,
        };
        if now.is_some() && now == self.leaving {
            return;
        }
        self.leaving = None;
        if now == self.open {
            return;
        }
        let reason = match screen {
            Screen::Covered => Closed::Busy,
            _ => Closed::Back,
        };
        if let Some(before) = self.open.take() {
            self.leave(before, reason, out);
        }
        self.open = now;
        if let Some(page) = now
            .and_then(|tab| self.tabs[tab].page)
            .and_then(|page| self.pages.get(&page))
        {
            out.push(ToServer::UiPauseOpened {
                page: page.page,
                serial: page.serial,
            });
        }
    }

    fn leave(&mut self, number: usize, reason: Closed, out: &mut Vec<ToServer>) {
        let tab = &mut self.tabs[number];
        if let Some(page) = tab.page {
            out.push(ToServer::UiPauseClosed { page, reason });
        }
        tab.stale |= !tab.over.is_empty();
        for page in tab.over.drain(..) {
            if !self.order.contains(&page) {
                self.pages.remove(&page);
            }
        }
        if tab.gone {
            *tab = Tab::default();
            self.reorder = true;
        }
    }

    /// What the player did in a tab.
    pub fn event(&mut self, event: Event, out: &mut Vec<ToServer>) {
        let (number, row, version, set) = match event {
            Event::Pressed { tab, row, version } => (tab, row, version, None),
            Event::Set {
                tab,
                row,
                version,
                value,
            } => (tab, row, version, Some(value)),
            Event::NoButton { .. } | Event::Input { .. } => return,
        };
        let Some(seen) = self.tabs.get(number).and_then(|tab| {
            let version = tab.versions.iter().find(|seen| seen.version == version)?;
            Some((version.page, version.serial, *version.rows.get(row)?))
        }) else {
            return;
        };
        let (page, serial, meaning) = seen;
        match meaning {
            Meaning::Back if set.is_none() => self.back(number, page, out),
            Meaning::Row { row, kind, value } => {
                let value = set.or_else(|| after_press(kind, value));
                let report = match value {
                    Some(value) => {
                        self.keep(number, page, row, value, set.is_none());
                        ToServer::UiPauseChanged {
                            page,
                            serial,
                            row,
                            value,
                        }
                    }
                    None => ToServer::UiPauseSelected { page, serial, row },
                };
                out.push(report);
            }
            Meaning::Back | Meaning::Nothing => {}
        }
    }

    /// The row that leads back from `page` was pressed.
    fn back(&mut self, number: usize, page: u32, out: &mut Vec<ToServer>) {
        let tab = &mut self.tabs[number];
        let Some(at) = tab.over.iter().position(|over| *over == page) else {
            return;
        };
        for left in tab.over.split_off(at) {
            if !self.order.contains(&left) {
                self.pages.remove(&left);
            }
        }
        tab.stale = true;
        out.push(ToServer::UiPauseClosed {
            page,
            reason: Closed::Back,
        });
        if let Some(under) = tab.top().and_then(|page| self.pages.get(&page)) {
            out.push(ToServer::UiPauseOpened {
                page: under.page,
                serial: under.serial,
            });
        }
    }

    /// The value the player gave a row, until the server sends the page again. A button that says
    /// its value has to say the new one; the game's own switch or gauge shows it already.
    fn keep(&mut self, number: usize, page: u32, row: u32, value: u8, said: bool) {
        let kept = self.pages.get_mut(&page).and_then(|page| {
            page.sections
                .iter_mut()
                .flat_map(|section| &mut section.rows)
                .nth(row as usize)
        });
        if let Some(kept) = kept {
            kept.value = value;
            self.tabs[number].stale |= said;
        }
        // The next press on the same version is on the new value.
        for version in &mut self.tabs[number].versions {
            for meaning in &mut version.rows {
                if let Meaning::Row {
                    row: of,
                    value: had,
                    ..
                } = meaning
                    && version.page == page
                    && *of == row
                {
                    *had = value;
                }
            }
        }
    }

    /// Write what changed to the game, and have the tab on screen built again, at most four times a
    /// second. `forms`: which of the game's own rows ours can be made as now.
    pub fn flush(&mut self, forms: Forms, now: Instant, menu: &mut impl Menu) {
        if forms != self.forms {
            self.forms = forms;
            for tab in &mut self.tabs {
                tab.stale |= tab.page.is_some();
            }
        }
        if std::mem::take(&mut self.reorder) {
            let shown = self.place();
            // New ones are written before the game may show them.
            for tab in &shown {
                if self.tabs[*tab].versions.is_empty() {
                    self.write(*tab, menu);
                }
            }
            menu.show(&shown);
        }
        for number in 0..TABS {
            if !self.tabs[number].stale {
                continue;
            }
            let on_screen = self.open == Some(number);
            let soon = self
                .built
                .is_some_and(|built| now.saturating_duration_since(built) < BUILD_GAP);
            if on_screen && soon {
                continue;
            }
            self.write(number, menu);
            if on_screen {
                self.built = Some(now);
                menu.rebuild();
            }
        }
    }

    /// Give each page of the entries a tab, the one it has when it has one; their tabs in order.
    fn place(&mut self) -> Vec<usize> {
        let mut shown = Vec::new();
        for page in self.order.clone() {
            if !self.pages.contains_key(&page) {
                continue;
            }
            let number = self.tab_of(page).or_else(|| {
                self.tabs
                    .iter()
                    .position(|tab| tab.page.is_none() && !tab.gone)
            });
            // As many tabs as a server may use: none is free only while one that is gone is on
            // screen, and then this runs again when it is left.
            let Some(number) = number else { continue };
            if self.tabs[number].page.is_none() {
                self.tabs[number] = Tab {
                    page: Some(page),
                    ..Tab::default()
                };
            }
            shown.push(number);
        }
        shown
    }

    fn write(&mut self, number: usize, menu: &mut impl Menu) {
        let tab = &mut self.tabs[number];
        tab.stale = false;
        let title = tab.page.and_then(|page| self.pages.get(&page));
        let shown = tab.top().and_then(|page| self.pages.get(&page));
        let (Some(title), Some(shown)) = (title, shown) else {
            tab.versions.clear();
            menu.write(number, &gone());
            return;
        };
        let (view, rows) = view(title, shown, self.forms);
        let version = menu.write(number, &view);
        if tab.versions.len() >= REMEMBERED {
            tab.versions.pop_front();
        }
        tab.versions.push_back(Version {
            version,
            page: shown.page,
            serial: shown.serial,
            rows,
        });
    }

    /// Everything goes: the server was left.
    pub fn clear(&mut self, menu: &mut impl Menu) {
        let used: Vec<usize> = (0..TABS)
            .filter(|&number| self.tabs[number].page.is_some() || self.tabs[number].gone)
            .collect();
        *self = Self {
            forms: self.forms,
            ..Self::default()
        };
        menu.show(&[]);
        for number in used {
            menu.write(number, &gone());
        }
        menu.rebuild();
    }
}

/// The value a press gives a row that is a button only because the game has no switch or gauge of
/// its own yet; none for a row the server is told is pressed.
fn after_press(kind: RowKind, value: u8) -> Option<u8> {
    match kind {
        RowKind::Toggle => Some(u8::from(value == 0)),
        RowKind::Slider => Some(if value >= wire::MAX_SLIDER {
            0
        } else {
            value + 1
        }),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tabs_tests.rs"]
mod tests;
