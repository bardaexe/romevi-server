// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the games report, checked against what each was sent.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use romevi_session::gameui::Closed;
use romevi_session::gameui::pause::{self as wire, RowKind};

use super::spec::{Own, SentRow};
use super::{DEEPEST, Fired, Pause, REPORTS_PER_SECOND};

/// Whether one more report fits in the second before `now`; then it is counted.
fn within_rate(times: &mut VecDeque<Instant>, now: Instant) -> bool {
    while times
        .front()
        .is_some_and(|at| now.saturating_duration_since(*at) >= Duration::from_secs(1))
    {
        times.pop_front();
    }
    let fits = times.len() < REPORTS_PER_SECOND;
    if fits {
        times.push_back(now);
    }
    fits
}

/// Which row of which version of a page a game reports on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reported {
    pub page: u32,
    pub serial: u32,
    /// From 0, of the rows sent.
    pub row: u32,
}

impl Pause {
    /// What `player`'s game said it can do.
    pub(crate) fn supports(&mut self, player: u64, support: wire::Support) {
        self.players.entry(player).or_default().support = support;
    }

    /// The row a report is on, as it was sent, when it counts: within the rate, on the version the
    /// game has, on a row that can be used. When it does not, the page is sent again, so what the
    /// game shows and what the server has agree.
    fn row_of(&mut self, now: Instant, player: u64, report: Reported) -> Option<SentRow> {
        let menu = self.players.get_mut(&player)?;
        let fits = within_rate(&mut menu.presses, now);
        self.dropped += u64::from(!fits);
        let held = menu.held.get_mut(&report.page)?;
        let row = held
            .rows
            .get(report.row as usize)
            .filter(|row| fits && held.serial == report.serial && !row.disabled)
            .cloned();
        held.stale |= row.is_none();
        row
    }

    /// The player pressed a row.
    pub(crate) fn selected(&mut self, now: Instant, player: u64, report: Reported) {
        let Some(row) = self.row_of(now, player, report) else {
            return;
        };
        let page = report.page;
        match row.kind {
            RowKind::Action => self.fired.push(Fired::Selected {
                page,
                player,
                row: row.id,
                index: report.row + 1,
            }),
            RowKind::Choice => self.next_choice(player, page, &row.id),
            RowKind::Page => self.follow(player, page, &row.id, now),
            RowKind::Text | RowKind::Toggle | RowKind::Slider => {}
        }
    }

    /// The choice after the one `player` has; the first after the last.
    fn next_choice(&mut self, player: u64, page: u32, row: &str) {
        let nothing = Own::default();
        let now_and_next = self.pages.get(&page).and_then(|kept| {
            let own = kept.own.get(&player).unwrap_or(&nothing);
            let (row, value) = own.row(kept.page.row(row)?);
            let last = usize::from(value) >= row.choices.len();
            Some((value, if last { 1 } else { value + 1 }))
        });
        if let Some((value, next)) = now_and_next {
            self.keep_value(player, page, row, value, next);
            self.changed(page, Some(player));
        }
    }

    /// Open the page a row of `page` leads to, in the same tab.
    fn follow(&mut self, player: u64, page: u32, row: &str, now: Instant) {
        let nothing = Own::default();
        let target = self.pages.get(&page).and_then(|kept| {
            let own = kept.own.get(&player).unwrap_or(&nothing);
            own.row(kept.page.row(row)?).0.page
        });
        let Some(target) = target.filter(|target| self.pages.contains_key(target)) else {
            return;
        };
        let Some(menu) = self.players.get(&player) else {
            return;
        };
        if menu.open.len() >= DEEPEST || menu.open.contains(&target) {
            return;
        }
        let tab = menu.held.get(&page).and_then(|held| held.within);
        self.send_page(player, target, Some(tab.unwrap_or(page)), now);
    }

    /// The player set a toggle or a slider to `value`.
    pub(crate) fn set_by_player(&mut self, now: Instant, player: u64, report: Reported, value: u8) {
        let Some(row) = self.row_of(now, player, report) else {
            return;
        };
        let fits = row
            .kind
            .set_by_the_game()
            .is_some_and(|values| values.contains(&value));
        match self.value(report.page, player, &row.id) {
            Some(previous) if fits => {
                self.keep_value(player, report.page, &row.id, previous, value);
            }
            _ => self.changed(report.page, Some(player)),
        }
    }

    /// Keep the value a player gave a row, and tell the resource when it is another.
    fn keep_value(&mut self, player: u64, page: u32, row: &str, previous: u8, value: u8) {
        let Some(kept) = self.pages.get_mut(&page).filter(|_| value != previous) else {
            return;
        };
        let own = kept.own.entry(player).or_default();
        own.values.insert(row.to_owned(), value);
        self.fired.push(Fired::Changed {
            page,
            player,
            row: row.to_owned(),
            value,
            previous,
        });
    }

    /// A page is on screen: the one of another tab, one opened over the last, or one gone back to.
    pub(crate) fn opened(&mut self, now: Instant, player: u64, page: u32) {
        let Some(menu) = self.players.get_mut(&player) else {
            return;
        };
        let Some(within) = menu.held.get(&page).map(|held| held.within) else {
            return;
        };
        if menu.open.last() == Some(&page) || !within_rate(&mut menu.openings, now) {
            return;
        }
        if let Some(at) = menu.open.iter().position(|open| *open == page) {
            // Back to one that was under it.
            let above = menu.open[at + 1];
            return self.close_from(player, above, "back");
        }
        let over_another = within.is_some() && within == menu.open.first().copied();
        if !over_another {
            self.close_all(player, "back");
        }
        if let Some(menu) = self.players.get_mut(&player) {
            menu.open.push(page);
            self.fired.push(Fired::Opened { page, player });
        }
    }

    /// The game says the page is no longer on screen.
    pub(crate) fn game_closed(&mut self, now: Instant, player: u64, page: u32, reason: Closed) {
        let Some(menu) = self.players.get_mut(&player) else {
            return;
        };
        let scripted = menu.scripted == Some(page);
        if scripted {
            menu.scripted = None;
            if reason == Closed::Back {
                menu.backed_out = Some(now);
            }
        }
        if menu.open.contains(&page) {
            self.close_from(player, page, reason.word());
        } else if scripted && reason == Closed::Busy {
            // `page:Open` that another screen of the game kept from opening.
            self.fired.push(Fired::Closed {
                page,
                player,
                reason: reason.word(),
            });
        }
    }

    /// `page` and every page opened over it are closed for `player`, the last first.
    pub(super) fn close_from(&mut self, player: u64, page: u32, reason: &'static str) {
        let Some(menu) = self.players.get_mut(&player) else {
            return;
        };
        let Some(at) = menu.open.iter().position(|open| *open == page) else {
            return;
        };
        for page in menu.open.split_off(at).into_iter().rev() {
            // The game lets go of a page opened from a row as it closes.
            menu.held
                .retain(|held_page, held| *held_page != page || held.tab);
            if let Some(held) = menu.held.get_mut(&page) {
                held.within = None;
            }
            self.fired.push(Fired::Closed {
                page,
                player,
                reason,
            });
        }
        if menu.open.is_empty() {
            // One that was sent for a row and did not get on screen goes too.
            menu.held.retain(|_, held| held.tab);
        }
    }

    /// Everything `player` has open is closed.
    pub(super) fn close_all(&mut self, player: u64, reason: &'static str) {
        let first = self
            .players
            .get(&player)
            .and_then(|menu| menu.open.first().copied());
        if let Some(first) = first {
            self.close_from(player, first, reason);
        }
    }
}
