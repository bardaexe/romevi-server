// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pages as their resource made them, one player's own version of a row, and a page as that
//! player's game is sent it.
use std::collections::BTreeMap;

use romevi_session::gameui as limits;
use romevi_session::gameui::pause::{self as wire, RowKind, clean};
use serde::Deserialize;

/// A row as its resource made it. Its `data` stays in the script.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Row {
    pub id: String,
    pub kind: RowKind,
    pub label: String,
    pub description: String,
    pub disabled: bool,
    pub hidden: bool,
    /// What a player starts with.
    pub value: u8,
    pub choices: Vec<String>,
    /// The page a `page` row opens.
    pub page: Option<u32>,
}

/// What a script changed of a row for one player; what is left out follows the row.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Change {
    pub label: Option<String>,
    pub description: Option<String>,
    pub disabled: Option<bool>,
    pub hidden: Option<bool>,
    pub choices: Option<Vec<String>>,
    pub page: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Section {
    pub title: String,
    pub rows: Vec<Row>,
}

/// A page as its resource made it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Page {
    pub title: String,
    pub description: String,
    pub back: String,
    pub sections: Vec<Section>,
}

impl Page {
    pub(super) fn row(&self, id: &str) -> Option<&Row> {
        self.sections
            .iter()
            .flat_map(|section| &section.rows)
            .find(|row| row.id == id)
    }

    pub(super) fn row_mut(&mut self, id: &str) -> Option<&mut Row> {
        self.sections
            .iter_mut()
            .flat_map(|section| &mut section.rows)
            .find(|row| row.id == id)
    }
}

impl Row {
    /// The row with one player's changes.
    pub(super) fn with(&self, change: Option<&Change>) -> Row {
        let mut row = self.clone();
        let Some(change) = change.cloned() else {
            return row;
        };
        row.label = change.label.unwrap_or(row.label);
        row.description = change.description.unwrap_or(row.description);
        row.disabled = change.disabled.unwrap_or(row.disabled);
        row.hidden = change.hidden.unwrap_or(row.hidden);
        row.choices = change.choices.unwrap_or(row.choices);
        row.page = change.page.or(row.page);
        row
    }

    /// `value` if the row can have it, else the nearest it can.
    pub(super) fn value_within(&self, value: u8) -> u8 {
        match self.kind {
            RowKind::Toggle => value.min(1),
            RowKind::Slider => value.min(wire::MAX_SLIDER),
            RowKind::Choice => value.clamp(1, self.choices.len().clamp(1, wire::MAX_CHOICES) as u8),
            RowKind::Action | RowKind::Text | RowKind::Page => 0,
        }
    }

    fn sent(&self, value: u8) -> wire::Row {
        wire::Row {
            kind: self.kind,
            label: clean(&self.label, limits::MAX_LABEL),
            description: clean(&self.description, limits::MAX_TEXT),
            disabled: self.disabled,
            value: self.value_within(value),
            choices: self
                .choices
                .iter()
                .take(wire::MAX_CHOICES)
                .map(|choice| clean(choice, wire::MAX_CHOICE))
                .collect(),
        }
    }
}

/// One player's own part of a page.
#[derive(Clone, Debug, Default)]
pub(super) struct Own {
    /// What scripts changed for them, by row.
    pub changes: BTreeMap<String, Change>,
    /// The values they set, or a script set for them, by row.
    pub values: BTreeMap<String, u8>,
}

impl Own {
    /// The row as this player has it, with their value.
    pub(super) fn row(&self, row: &Row) -> (Row, u8) {
        let own = row.with(self.changes.get(&row.id));
        let value = self.values.get(&row.id).copied().unwrap_or(row.value);
        let value = own.value_within(value);
        (own, value)
    }
}

/// A row as it was sent, for the checks of what the game reports.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SentRow {
    pub id: String,
    pub kind: RowKind,
    pub disabled: bool,
}

/// The page as this player sees it (no serial yet), and its rows in the order the game counts
/// them.
pub(super) fn sent(id: u32, page: &Page, own: &Own) -> (wire::Page, Vec<SentRow>) {
    let mut rows = Vec::new();
    let mut sections = Vec::new();
    for section in page.sections.iter().take(wire::MAX_SECTIONS) {
        let mut shown = Vec::new();
        for row in &section.rows {
            let (row, value) = own.row(row);
            if row.hidden || rows.len() >= wire::MAX_ROWS {
                continue;
            }
            shown.push(row.sent(value));
            rows.push(SentRow {
                id: row.id,
                kind: row.kind,
                disabled: row.disabled,
            });
        }
        if !shown.is_empty() {
            sections.push(wire::Section {
                title: clean(&section.title, wire::MAX_TITLE),
                rows: shown,
            });
        }
    }
    let page = wire::Page {
        page: id,
        serial: 0,
        title: clean(&page.title, wire::MAX_TITLE),
        description: clean(&page.description, limits::MAX_TEXT),
        back: clean(&page.back, wire::MAX_TITLE),
        sections,
        tab: None,
    };
    (page, rows)
}
