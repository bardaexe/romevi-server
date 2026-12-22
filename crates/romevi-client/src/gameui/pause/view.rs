// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A page as its tab shows it, and what each row of the tab means.

use romevi_game::ui::pause::model::{Form, Row, Section, View};
use romevi_session::gameui::pause::{self as wire, Page, RowKind};

/// What a tab says whose page went while the player looked at it.
const GONE: &str = "This page is no longer available.";
/// How a switch says its value where the game's own cannot be made.
const ON: &str = "On";
const OFF: &str = "Off";

/// Which of the game's own rows ours can be made as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Forms {
    pub switch: bool,
    pub gauge: bool,
}

/// What a row of a tab is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Meaning {
    /// The row that leads back to the page this one was opened from.
    Back,
    /// Row `row` of the page (from 0, every section's in one count), with its value.
    Row { row: u32, kind: RowKind, value: u8 },
    /// Words of the framework's own.
    Nothing,
}

/// `shown` in the tab of `title`: the same page, or one opened over it, which then gets a row that
/// leads back.
pub(super) fn view(title: &Page, shown: &Page, forms: Forms) -> (View, Vec<Meaning>) {
    let nested = title.page != shown.page;
    let mut meanings = Vec::new();
    let mut sections: Vec<Section> = shown
        .sections
        .iter()
        .map(|section| Section {
            heading: section.title.clone(),
            rows: section
                .rows
                .iter()
                .map(|row| {
                    meanings.push(Meaning::Row {
                        row: meanings.len() as u32,
                        kind: row.kind,
                        value: row.value,
                    });
                    made(row, forms)
                })
                .collect(),
        })
        .collect();
    if sections.is_empty() {
        // The game is never handed a tab without a row.
        sections.push(Section {
            heading: String::new(),
            rows: vec![line(&shown.title)],
        });
        meanings.push(Meaning::Nothing);
    }
    if nested {
        // The tab keeps its own name: the page's stands over its first rows.
        let first = &mut sections[0].heading;
        *first = if first.is_empty() {
            shown.title.clone()
        } else {
            format!("{}: {first}", shown.title)
        };
        if let Some(last) = sections.last_mut() {
            last.rows.push(Row {
                form: Form::Button,
                label: shown.back.clone(),
                ..Row::default()
            });
            meanings.push(Meaning::Back);
        }
    }
    let view = View {
        label: title.title.clone(),
        help: title.description.clone(),
        sections,
    };
    (view, meanings)
}

/// A tab whose page is gone.
pub(super) fn gone() -> View {
    View {
        // The tab's name goes at the next opening, with the tab.
        label: " ".into(),
        help: String::new(),
        sections: vec![Section {
            heading: String::new(),
            rows: vec![line(GONE)],
        }],
    }
}

fn line(words: &str) -> Row {
    Row {
        form: Form::Line,
        label: words.into(),
        ..Row::default()
    }
}

/// A row as the game can show it. The game's own switch and gauge have no greyed look of ours, so
/// a greyed one is a button that says its value.
fn made(row: &wire::Row, forms: Forms) -> Row {
    let saying = |value: &str| (Form::Button, format!("{}: {value}", row.label));
    let (form, label) = match row.kind {
        RowKind::Text => (Form::Line, row.label.clone()),
        RowKind::Action | RowKind::Page => (Form::Button, row.label.clone()),
        RowKind::Toggle if forms.switch && !row.disabled => (Form::Switch, row.label.clone()),
        RowKind::Toggle => saying(if row.value == 0 { OFF } else { ON }),
        RowKind::Slider if forms.gauge && !row.disabled => (Form::Gauge, row.label.clone()),
        RowKind::Slider => saying(&row.value.to_string()),
        RowKind::Choice => {
            let chosen = usize::from(row.value).checked_sub(1);
            saying(
                chosen
                    .and_then(|chosen| row.choices.get(chosen))
                    .map_or("", String::as_str),
            )
        }
    };
    Row {
        form,
        label,
        help: row.description.clone(),
        greyed: row.disabled,
        value: row.value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Forms = Forms {
        switch: true,
        gauge: true,
    };

    fn row(kind: RowKind, value: u8) -> wire::Row {
        wire::Row {
            kind,
            label: "Colour".into(),
            value,
            choices: vec!["Red".into(), "Blue".into()],
            ..wire::Row::default()
        }
    }

    fn page(id: u32, rows: Vec<wire::Row>) -> Page {
        Page {
            page: id,
            title: format!("Page {id}"),
            back: "Return".into(),
            sections: vec![wire::Section {
                title: "First".into(),
                rows,
            }],
            ..Page::default()
        }
    }

    #[test]
    fn a_switch_and_a_gauge_say_their_value_where_the_game_has_none() {
        let shown = |row: &wire::Row, forms| {
            let made = made(row, forms);
            (made.form, made.label)
        };
        let label = String::from("Colour");
        assert_eq!(
            shown(&row(RowKind::Toggle, 1), ALL),
            (Form::Switch, label.clone())
        );
        assert_eq!(shown(&row(RowKind::Slider, 7), ALL), (Form::Gauge, label));
        let none = Forms::default();
        for (kind, value, words) in [
            (RowKind::Toggle, 1, "Colour: On"),
            (RowKind::Toggle, 0, "Colour: Off"),
            (RowKind::Slider, 7, "Colour: 7"),
            (RowKind::Choice, 2, "Colour: Blue"),
        ] {
            let expected = (Form::Button, words.to_owned());
            assert_eq!(shown(&row(kind, value), none), expected);
            let greyed = wire::Row {
                disabled: true,
                ..row(kind, value)
            };
            assert_eq!(shown(&greyed, ALL), expected, "greyed");
        }
    }

    #[test]
    fn a_page_opened_from_a_row_has_a_row_that_leads_back() {
        let first = page(1, vec![row(RowKind::Page, 0)]);
        let second = page(2, vec![row(RowKind::Text, 0)]);
        let (shown, meanings) = view(&first, &second, ALL);
        assert_eq!(shown.label, "Page 1");
        assert_eq!(shown.sections[0].heading, "Page 2: First");
        assert_eq!(shown.sections[0].rows[1].label, "Return");
        assert_eq!(meanings[1], Meaning::Back);
        let (alone, meanings) = view(&first, &first, ALL);
        assert_eq!(alone.sections[0].rows.len(), 1);
        assert_eq!(meanings.len(), 1);
    }

    #[test]
    fn a_page_with_nothing_to_show_still_has_a_row() {
        let empty = Page {
            sections: vec![],
            ..page(3, vec![])
        };
        let (shown, meanings) = view(&empty, &empty, ALL);
        assert_eq!(shown.sections[0].rows[0].label, "Page 3");
        assert_eq!(meanings, [Meaning::Nothing]);
        assert_eq!(gone().sections[0].rows[0].form, Form::Line);
    }
}
