// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The one menu a game shows at a time, a resource's menu or a dialog, without the game: the
//! game's list menu is a [`Screen`]. The menu reads the buttons itself ([`Runner`]); what the
//! player chose, where they moved and why it closed become reports for the server.
//!
//! A dialog is shown on the list menu: its title as the header, its choices as rows, its text as
//! a `card` notice. Back answers it with no choice.

use std::time::{Duration, Instant};

use romevi_session::gameui::{Closed, Row};
use romevi_session::packet::ToServer;

use super::runner::{Button, Outcome, Runner, Shown};

/// The least time between two highlight reports (five a second at most).
pub(crate) const HIGHLIGHT_GAP: Duration = Duration::from_millis(200);

/// The game's list menu, as the menu needs it.
pub(crate) trait Screen {
    /// Show these rows (the header first) with row `highlight` highlighted, at a place of the
    /// world or in the middle of the screen. Replaces what was shown.
    fn show(
        &mut self,
        rows: &[Shown],
        highlight: usize,
        at: Option<[f32; 3]>,
    ) -> Result<(), String>;
    /// Move the highlight on the rows shown.
    fn highlight(&mut self, row: usize);
    /// Take the menu down and give its words back.
    fn close(&mut self);
    /// The menu button pressed this frame.
    fn pressed(&mut self) -> Option<Button>;
    /// Whether the game's own menu, map or a screen of its own is up.
    fn busy(&mut self) -> bool;
    /// Keep what the player's buttons would do behind the menu from happening this frame.
    fn hold_controls(&mut self);
    /// Show a dialog's text.
    fn card(&mut self, title: &str, text: &str);
}

/// Whose the menu is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    Menu(u32),
    Dialog(u32),
}

struct Open {
    owner: Owner,
    runner: Runner,
    at: Option<[f32; 3]>,
    /// Shown in the game: the page and list are up to date.
    shown: bool,
    /// The item last reported highlighted, and when.
    reported: Option<usize>,
    reported_at: Option<Instant>,
}

/// The menu of one game.
#[derive(Default)]
pub(crate) struct Menus {
    open: Option<Open>,
    /// A dialog's text, to show with it.
    card: Option<(String, String)>,
}

impl Menus {
    /// Whose menu is open.
    pub(crate) fn owner(&self) -> Option<Owner> {
        self.open.as_ref().map(|open| open.owner)
    }

    /// Open a resource's menu; it replaces one open (and answers a dialog with no choice).
    pub(crate) fn open_menu(
        &mut self,
        serial: u32,
        title: &str,
        rows: Vec<Row>,
        highlight: usize,
        at: Option<[f32; 3]>,
        out: &mut Vec<ToServer>,
    ) {
        self.replace(out);
        self.open = Some(Open {
            owner: Owner::Menu(serial),
            runner: Runner::new(title, rows, highlight),
            at,
            shown: false,
            reported: Some(highlight),
            reported_at: None,
        });
    }

    /// Ask with a dialog; it replaces what is open.
    pub(crate) fn open_dialog(
        &mut self,
        id: u32,
        title: &str,
        text: &str,
        choices: &[String],
        out: &mut Vec<ToServer>,
    ) {
        self.replace(out);
        let rows = choices
            .iter()
            .map(|choice| Row {
                label: choice.clone(),
                ..Row::default()
            })
            .collect();
        self.open = Some(Open {
            owner: Owner::Dialog(id),
            runner: Runner::new(title, rows, 0),
            at: None,
            shown: false,
            reported: None,
            reported_at: None,
        });
        self.card = (!text.is_empty()).then(|| (title.to_owned(), text.to_owned()));
    }

    /// What was open when another opens: a dialog is answered with no choice; a menu the server
    /// replaced needs no report.
    fn replace(&mut self, out: &mut Vec<ToServer>) {
        if let Some(Open {
            owner: Owner::Dialog(id),
            ..
        }) = self.open
        {
            out.push(ToServer::UiDialogAnswer { id, choice: None });
        }
        if let Some(open) = self.open.as_mut() {
            open.shown = false;
        }
    }

    /// New rows for menu `before`, now `serial`.
    pub(crate) fn rows(&mut self, serial: u32, before: u32, rows: Vec<Row>) {
        if let Some(open) = self.open.as_mut()
            && open.owner == Owner::Menu(before)
        {
            open.owner = Owner::Menu(serial);
            open.runner.replace(rows);
            open.reported = open.runner.highlighted();
            open.shown = false;
        }
    }

    /// The server closed `owner`'s menu.
    pub(crate) fn close(&mut self, owner: Owner, screen: &mut dyn Screen) {
        if self.owner() == Some(owner) {
            self.open = None;
            self.card = None;
            screen.close();
        }
    }

    /// Close whatever is open with no report (the session ended).
    pub(crate) fn forget(&mut self, screen: Option<&mut dyn Screen>) {
        if self.open.take().is_some()
            && let Some(screen) = screen
        {
            screen.close();
        }
        self.card = None;
    }

    /// One frame.
    pub(crate) fn step(&mut self, screen: &mut dyn Screen, now: Instant, out: &mut Vec<ToServer>) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if screen.busy() {
            let owner = open.owner;
            self.open = None;
            self.card = None;
            screen.close();
            out.push(closed(owner, Closed::Busy));
            return;
        }
        if !open.shown {
            let (rows, highlight) = open.runner.shown();
            if let Err(error) = screen.show(&rows, highlight, open.at) {
                tracing::warn!("a menu could not be shown: {error}");
                let owner = open.owner;
                self.open = None;
                self.card = None;
                screen.close();
                out.push(closed(owner, Closed::Busy));
                return;
            }
            open.shown = true;
            if let Some((title, text)) = self.card.take() {
                screen.card(&title, &text);
            }
        }
        screen.hold_controls();
        let Some(button) = screen.pressed() else {
            report_highlight(open, now, out);
            return;
        };
        match open.runner.press(button) {
            Outcome::Nothing => {}
            Outcome::Moved => screen.highlight(open.runner.cursor),
            Outcome::Page => open.shown = false,
            Outcome::Chosen(item) => match open.owner {
                Owner::Menu(serial) => out.push(ToServer::UiMenuSelected {
                    serial,
                    row: item as u32,
                }),
                Owner::Dialog(id) => {
                    out.push(ToServer::UiDialogAnswer {
                        id,
                        choice: Some(item as u32 + 1),
                    });
                    self.open = None;
                    screen.close();
                    return;
                }
            },
            Outcome::Closed => {
                let owner = open.owner;
                self.open = None;
                self.card = None;
                screen.close();
                out.push(closed(owner, Closed::Back));
                return;
            }
        }
        report_highlight(open, now, out);
    }
}

/// A menu's highlight moved: reported at most every [`HIGHLIGHT_GAP`], the last place kept.
fn report_highlight(open: &mut Open, now: Instant, out: &mut Vec<ToServer>) {
    let Owner::Menu(serial) = open.owner else {
        return;
    };
    let item = open.runner.highlighted();
    if item == open.reported
        || open
            .reported_at
            .is_some_and(|at| now.saturating_duration_since(at) < HIGHLIGHT_GAP)
    {
        return;
    }
    open.reported = item;
    open.reported_at = Some(now);
    if let Some(item) = item {
        out.push(ToServer::UiMenuHighlighted {
            serial,
            row: item as u32,
        });
    }
}

fn closed(owner: Owner, reason: Closed) -> ToServer {
    match owner {
        Owner::Menu(serial) => ToServer::UiMenuClosed { serial, reason },
        // A dialog the player could not see is answered with no choice.
        Owner::Dialog(id) => ToServer::UiDialogAnswer { id, choice: None },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        shown: Vec<Vec<Shown>>,
        highlighted: Vec<usize>,
        closed: usize,
        presses: Vec<Button>,
        busy: bool,
        cards: Vec<(String, String)>,
        fail: bool,
    }

    impl Screen for Fake {
        fn show(
            &mut self,
            rows: &[Shown],
            highlight: usize,
            _: Option<[f32; 3]>,
        ) -> Result<(), String> {
            if self.fail {
                return Err("no".into());
            }
            self.shown.push(rows.to_vec());
            self.highlighted.push(highlight);
            Ok(())
        }
        fn highlight(&mut self, row: usize) {
            self.highlighted.push(row);
        }
        fn close(&mut self) {
            self.closed += 1;
        }
        fn pressed(&mut self) -> Option<Button> {
            (!self.presses.is_empty()).then(|| self.presses.remove(0))
        }
        fn busy(&mut self) -> bool {
            self.busy
        }
        fn hold_controls(&mut self) {}
        fn card(&mut self, title: &str, text: &str) {
            self.cards.push((title.into(), text.into()));
        }
    }

    fn rows(n: usize) -> Vec<Row> {
        (0..n)
            .map(|i| Row {
                label: format!("Row {i}"),
                ..Row::default()
            })
            .collect()
    }

    #[test]
    fn a_menu_reports_choices_highlights_and_back() {
        let (mut menus, mut fake, mut out, now) = (
            Menus::default(),
            Fake::default(),
            Vec::new(),
            Instant::now(),
        );
        menus.open_menu(7, "Shop", rows(3), 0, None, &mut out);
        menus.step(&mut fake, now, &mut out);
        assert_eq!(fake.shown.len(), 1);
        assert_eq!(fake.shown[0][0].text, "Shop");
        assert!(out.is_empty());
        fake.presses = vec![Button::Down];
        menus.step(&mut fake, now, &mut out);
        assert_eq!(fake.highlighted, [1, 2]);
        assert_eq!(out, [ToServer::UiMenuHighlighted { serial: 7, row: 1 }]);
        out.clear();
        // Within the gap: not yet; after it, the last place.
        fake.presses = vec![Button::Down];
        menus.step(&mut fake, now, &mut out);
        assert!(out.is_empty());
        menus.step(&mut fake, now + HIGHLIGHT_GAP, &mut out);
        assert_eq!(out, [ToServer::UiMenuHighlighted { serial: 7, row: 2 }]);
        out.clear();
        fake.presses = vec![Button::Accept];
        menus.step(&mut fake, now + HIGHLIGHT_GAP, &mut out);
        assert_eq!(out, [ToServer::UiMenuSelected { serial: 7, row: 2 }]);
        assert_eq!(menus.owner(), Some(Owner::Menu(7)));
        out.clear();
        fake.presses = vec![Button::Back];
        menus.step(&mut fake, now + HIGHLIGHT_GAP, &mut out);
        assert_eq!(
            out,
            [ToServer::UiMenuClosed {
                serial: 7,
                reason: Closed::Back
            }]
        );
        assert_eq!(fake.closed, 1);
        assert_eq!(menus.owner(), None);
    }

    #[test]
    fn the_games_own_screens_close_a_menu_as_busy() {
        let (mut menus, mut fake, mut out, now) = (
            Menus::default(),
            Fake::default(),
            Vec::new(),
            Instant::now(),
        );
        menus.open_menu(3, "Shop", rows(2), 0, None, &mut out);
        menus.step(&mut fake, now, &mut out);
        fake.busy = true;
        menus.step(&mut fake, now, &mut out);
        assert_eq!(
            out,
            [ToServer::UiMenuClosed {
                serial: 3,
                reason: Closed::Busy
            }]
        );
        // One that could not be shown closes as busy too.
        let mut fake = Fake {
            fail: true,
            ..Fake::default()
        };
        out.clear();
        menus.open_menu(4, "Shop", rows(2), 0, None, &mut out);
        menus.step(&mut fake, now, &mut out);
        assert_eq!(
            out,
            [ToServer::UiMenuClosed {
                serial: 4,
                reason: Closed::Busy
            }]
        );
    }

    #[test]
    fn new_rows_move_to_the_new_serial_and_the_server_closes_by_serial() {
        let (mut menus, mut fake, mut out, now) = (
            Menus::default(),
            Fake::default(),
            Vec::new(),
            Instant::now(),
        );
        menus.open_menu(3, "Shop", rows(2), 1, None, &mut out);
        menus.step(&mut fake, now, &mut out);
        menus.rows(5, 4, rows(4));
        assert_eq!(menus.owner(), Some(Owner::Menu(3)));
        menus.rows(5, 3, rows(4));
        assert_eq!(menus.owner(), Some(Owner::Menu(5)));
        menus.step(&mut fake, now, &mut out);
        assert_eq!(fake.shown.len(), 2);
        assert_eq!(*fake.highlighted.last().unwrap(), 2);
        assert!(out.is_empty());
        menus.close(Owner::Menu(3), &mut fake);
        assert_eq!(fake.closed, 0);
        menus.close(Owner::Menu(5), &mut fake);
        assert_eq!(fake.closed, 1);
        assert!(out.is_empty());
    }

    #[test]
    fn a_dialog_answers_with_the_choice_or_none() {
        let (mut menus, mut fake, mut out, now) = (
            Menus::default(),
            Fake::default(),
            Vec::new(),
            Instant::now(),
        );
        let choices = ["Yes".to_owned(), "No".to_owned()];
        menus.open_dialog(2, "Garage", "Sell it?", &choices, &mut out);
        menus.step(&mut fake, now, &mut out);
        assert_eq!(fake.cards, [("Garage".into(), "Sell it?".into())]);
        fake.presses = vec![Button::Down, Button::Accept];
        menus.step(&mut fake, now, &mut out);
        menus.step(&mut fake, now, &mut out);
        assert_eq!(
            out,
            [ToServer::UiDialogAnswer {
                id: 2,
                choice: Some(2)
            }]
        );
        assert_eq!(menus.owner(), None);
        out.clear();
        // Replaced by a menu: answered with none.
        menus.open_dialog(3, "Garage", "", &choices, &mut out);
        menus.open_menu(9, "Shop", rows(1), 0, None, &mut out);
        assert_eq!(
            out,
            [ToServer::UiDialogAnswer {
                id: 3,
                choice: None
            }]
        );
        out.clear();
        menus.open_dialog(4, "", "", &choices, &mut out);
        menus.step(&mut fake, now, &mut out);
        fake.presses = vec![Button::Back];
        menus.step(&mut fake, now, &mut out);
        assert_eq!(
            out,
            [ToServer::UiDialogAnswer {
                id: 4,
                choice: None
            }]
        );
    }
}
