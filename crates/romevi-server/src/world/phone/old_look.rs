// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a game that cannot show the apps of `romevi_session::phone::apps` (an older one) shows
//! of them: the view of a list app on the borrowed list screen, without pictures, buttons, tabs
//! and writing; and in a page app's place, that it needs a newer ROME VI.

use romevi_session::phone::apps::{Act, Row, View};
use romevi_session::phone::{MAX_LIST, Rows};

use super::parts::{BACK, screen};
use super::views::KEY_BACK;

/// The entries of one view there: the list page holds them, the rows that turn it, and back.
pub(super) const ROOM: usize = MAX_LIST - 3;
/// The second row, which opens the list page.
const ALL: &str = "Show all";
/// What a page app says there.
const NEEDS_NEWER: &str = "This app needs a newer ROME VI";
const HOW: &str = "Update ROME VI to open it";

/// A row's one line there.
fn line(row: &Row) -> String {
    let words = if row.label.is_empty() {
        &row.text
    } else {
        &row.label
    };
    let words = words.replace('\n', " ");
    if row.note.is_empty() {
        words
    } else {
        format!("{words} · {}", row.note)
    }
}

/// The rows of the list page, and each one's number in the view.
fn listed(view: &View) -> Vec<(u32, String)> {
    let mut rows: Vec<(u32, String)> = view
        .rows
        .iter()
        .map(|row| (row.key, line(row)))
        .filter(|(_, words)| !words.trim().is_empty())
        .collect();
    let most = MAX_LIST - usize::from(view.back);
    let over = rows.len().saturating_sub(most);
    rows.drain(..over);
    if view.back {
        rows.push((KEY_BACK, BACK.to_owned()));
    }
    rows
}

/// The view on the borrowed screen.
pub(super) fn rows(view: &View) -> Rows {
    let listed = listed(view);
    let Some((_, first)) = listed.first() else {
        return screen(&view.title, "", &[&view.empty, BACK], Vec::new());
    };
    let all = listed.iter().map(|(_, words)| words.clone()).collect();
    screen(&view.title, "", &[first, ALL], all)
}

/// What row `row` of it (of its list page with `list`) is in the view.
pub(super) fn act(view: &View, row: u32, list: bool) -> Option<Act> {
    let at = usize::try_from(row).ok()?;
    if !list && at != 0 {
        return None;
    }
    let (key, _) = *listed(view).get(at)?;
    Some(if key == KEY_BACK {
        Act::Back
    } else {
        Act::Row(key)
    })
}

/// A page app there.
pub(super) fn no_page(title: &str) -> Rows {
    screen(title, "", &[NEEDS_NEWER, HOW], Vec::new())
}
