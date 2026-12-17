// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The list menu's logic, without the game: which rows a page shows, where the highlight is,
//! categories as lists of their own, paging, and what the player's buttons mean. The game's
//! list menu holds what [`MENU_LABELS`] labels allow (`romevi_game::ui::list_menu`): a header
//! row (the title, a category's name, the page) and the rows, a row with a second line taking
//! two labels. Moving down past a page's last row turns the page; up past its first turns back.

use romevi_session::gameui::Row;

/// The labels a page may lend.
pub(crate) const MENU_LABELS: usize = romevi_game::ui::list_menu::MENU_LABELS;

/// What a row of the game's list is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Entry {
    /// The title (or the category's name) and the page: never highlighted.
    Header(String),
    /// Item `n` of the rows the server sent (from 0).
    Item(usize),
    /// A category's row, which opens its items.
    Category(String),
}

/// One row as the game shows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shown {
    pub text: String,
    /// The second line: the price and the description.
    pub subtext: Option<String>,
    pub enabled: bool,
}

/// A button of the game's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Button {
    Up,
    Down,
    Accept,
    Back,
}

/// What a button did.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Outcome {
    /// Nothing for the game or the server.
    Nothing,
    /// The highlight moved on the page shown.
    Moved,
    /// Another page or list: show it again.
    Page,
    /// The player chose item `n`.
    Chosen(usize),
    /// Back on the first list: the menu closes.
    Closed,
}

/// One open menu.
#[derive(Clone, Debug)]
pub(crate) struct Runner {
    pub title: String,
    pub rows: Vec<Row>,
    /// The category whose items are shown, or the first list.
    pub list: Option<String>,
    pub page: usize,
    /// The highlighted entry of the page (an index into [`Runner::entries`]).
    pub cursor: usize,
}

/// The cost of a row in labels.
fn cost(row: &Row) -> usize {
    if subtext(row).is_some() { 2 } else { 1 }
}

/// A row's second line.
fn subtext(row: &Row) -> Option<String> {
    match (row.price.is_empty(), row.description.is_empty()) {
        (true, true) => None,
        (false, true) => Some(row.price.clone()),
        (true, false) => Some(row.description.clone()),
        (false, false) => Some(format!("{}  {}", row.price, row.description)),
    }
}

impl Runner {
    /// A menu showing `rows`, with item `highlight` highlighted where it can be.
    pub(crate) fn new(title: &str, rows: Vec<Row>, highlight: usize) -> Self {
        let mut runner = Self {
            title: title.to_owned(),
            rows,
            list: None,
            page: 0,
            cursor: 0,
        };
        runner.focus_item(highlight);
        runner
    }

    /// The entries of the list shown, before paging.
    fn list_entries(&self) -> Vec<Entry> {
        match &self.list {
            Some(category) => self
                .rows
                .iter()
                .enumerate()
                .filter(|(_, row)| &row.category == category)
                .map(|(i, _)| Entry::Item(i))
                .collect(),
            None => {
                let mut seen: Vec<&str> = Vec::new();
                let mut out = Vec::new();
                for (i, row) in self.rows.iter().enumerate() {
                    if row.category.is_empty() {
                        out.push(Entry::Item(i));
                    } else if !seen.contains(&row.category.as_str()) {
                        seen.push(&row.category);
                        out.push(Entry::Category(row.category.clone()));
                    }
                }
                out
            }
        }
    }

    fn entry_cost(&self, entry: &Entry) -> usize {
        match entry {
            Entry::Item(i) => self.rows.get(*i).map_or(1, cost),
            _ => 1,
        }
    }

    /// The list split into pages: each page's entries, without the header.
    fn pages(&self) -> Vec<Vec<Entry>> {
        let entries = self.list_entries();
        let header = 1;
        let mut pages: Vec<Vec<Entry>> = Vec::new();
        let mut page: Vec<Entry> = Vec::new();
        let mut used = header;
        for entry in entries {
            let cost = self.entry_cost(&entry);
            if !page.is_empty() && used + cost > MENU_LABELS {
                pages.push(std::mem::take(&mut page));
                used = header;
            }
            used += cost;
            page.push(entry);
        }
        if !page.is_empty() || pages.is_empty() {
            pages.push(page);
        }
        pages
    }

    /// The entries of the page shown, the header first.
    pub(crate) fn entries(&self) -> Vec<Entry> {
        let pages = self.pages();
        let page = self.page.min(pages.len() - 1);
        let name = self.list.clone().unwrap_or_else(|| self.title.clone());
        let header = if pages.len() > 1 {
            format!("{name}  {}/{}", page + 1, pages.len())
        } else {
            name
        };
        let mut out = vec![Entry::Header(header)];
        out.extend(pages[page].iter().cloned());
        out
    }

    /// The page as the game shows it, and the highlighted row.
    pub(crate) fn shown(&self) -> (Vec<Shown>, usize) {
        let rows = self
            .entries()
            .into_iter()
            .map(|entry| match entry {
                Entry::Header(text) => Shown {
                    text,
                    subtext: None,
                    enabled: false,
                },
                Entry::Category(name) => Shown {
                    text: name,
                    subtext: None,
                    enabled: true,
                },
                Entry::Item(i) => {
                    let row = &self.rows[i];
                    Shown {
                        text: row.label.clone(),
                        subtext: subtext(row),
                        enabled: !row.disabled,
                    }
                }
            })
            .collect();
        (rows, self.cursor)
    }

    /// The labels the page lends.
    #[cfg(test)]
    pub(crate) fn labels(&self) -> usize {
        self.shown()
            .0
            .iter()
            .map(|row| if row.subtext.is_some() { 2 } else { 1 })
            .sum()
    }

    /// The item highlighted, if the highlight is on one.
    pub(crate) fn highlighted(&self) -> Option<usize> {
        match self.entries().get(self.cursor) {
            Some(Entry::Item(i)) => Some(*i),
            _ => None,
        }
    }

    /// Put the highlight on item `item`: on its page, in its category's list when it has one.
    fn focus_item(&mut self, item: usize) {
        self.list = self
            .rows
            .get(item)
            .map(|row| row.category.clone())
            .filter(|category| !category.is_empty());
        let target = Entry::Item(item.min(self.rows.len().saturating_sub(1)));
        self.focus(&target);
    }

    /// Put the highlight on `entry` of the list shown (the first entry when it has none).
    fn focus(&mut self, entry: &Entry) {
        let pages = self.pages();
        for (page, entries) in pages.iter().enumerate() {
            if let Some(at) = entries.iter().position(|e| e == entry) {
                self.page = page;
                self.cursor = at + 1;
                return;
            }
        }
        self.page = 0;
        self.cursor = 1.min(pages[0].len());
    }

    /// What `button` does.
    pub(crate) fn press(&mut self, button: Button) -> Outcome {
        let pages = self.pages().len();
        let entries = self.entries();
        let last = entries.len() - 1;
        match button {
            Button::Down if self.cursor < last => {
                self.cursor += 1;
                Outcome::Moved
            }
            Button::Down if self.page + 1 < pages => {
                self.page += 1;
                self.cursor = 1;
                Outcome::Page
            }
            Button::Up if self.cursor > 1 => {
                self.cursor -= 1;
                Outcome::Moved
            }
            Button::Up if self.page > 0 => {
                self.page -= 1;
                self.cursor = self.entries().len() - 1;
                Outcome::Page
            }
            Button::Up | Button::Down => Outcome::Nothing,
            Button::Accept => match entries.get(self.cursor) {
                Some(Entry::Item(i)) if !self.rows[*i].disabled => Outcome::Chosen(*i),
                Some(Entry::Category(name)) => {
                    self.list = Some(name.clone());
                    self.page = 0;
                    self.cursor = 1.min(self.entries().len() - 1);
                    Outcome::Page
                }
                _ => Outcome::Nothing,
            },
            Button::Back => match self.list.take() {
                Some(category) => {
                    self.focus(&Entry::Category(category));
                    Outcome::Page
                }
                None => Outcome::Closed,
            },
        }
    }

    /// New rows from the server: the same list and highlighted item where they still are.
    pub(crate) fn replace(&mut self, rows: Vec<Row>) {
        let item = self.highlighted();
        let list = self.list.clone();
        self.rows = rows;
        let still = list.filter(|category| self.rows.iter().any(|row| &row.category == category));
        match item {
            Some(item) if item < self.rows.len() => self.focus_item(item),
            _ => {
                self.list = still;
                let page = self.page.min(self.pages().len() - 1);
                self.page = page;
                let last = self.entries().len() - 1;
                self.cursor = self.cursor.clamp(1.min(last), last);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(label: &str) -> Row {
        Row {
            label: label.into(),
            ..Row::default()
        }
    }

    fn rows(n: usize) -> Vec<Row> {
        (0..n).map(|i| row(&format!("Row {i}"))).collect()
    }

    #[test]
    fn a_page_holds_what_its_labels_allow_and_the_header_says_the_page() {
        let runner = Runner::new("Shop", rows(25), 0);
        // 11 labels: the header and ten rows.
        assert_eq!(runner.entries().len(), MENU_LABELS);
        assert_eq!(runner.entries()[0], Entry::Header("Shop  1/3".into()));
        assert!(runner.labels() <= MENU_LABELS);
        // Rows with a second line take two labels.
        let priced: Vec<Row> = (0..10)
            .map(|i| Row {
                price: format!("${i}"),
                ..row("Item")
            })
            .collect();
        let runner = Runner::new("Shop", priced, 0);
        assert_eq!(runner.entries().len(), 1 + 5);
        assert_eq!(runner.labels(), 11);
        assert_eq!(runner.shown().0[1].subtext.as_deref(), Some("$0"));
        // One page: no page number.
        assert_eq!(
            Runner::new("Shop", rows(3), 0).entries()[0],
            Entry::Header("Shop".into())
        );
    }

    #[test]
    fn moving_past_a_pages_ends_turns_it() {
        let mut runner = Runner::new("Shop", rows(25), 0);
        assert_eq!(runner.highlighted(), Some(0));
        for _ in 0..9 {
            assert_eq!(runner.press(Button::Down), Outcome::Moved);
        }
        assert_eq!(runner.highlighted(), Some(9));
        assert_eq!(runner.press(Button::Down), Outcome::Page);
        assert_eq!(runner.highlighted(), Some(10));
        assert_eq!(runner.press(Button::Up), Outcome::Page);
        assert_eq!(runner.highlighted(), Some(9));
        // The header is never highlighted; the first row's up on the first page does nothing.
        let mut runner = Runner::new("Shop", rows(3), 0);
        assert_eq!(runner.press(Button::Up), Outcome::Nothing);
        assert_eq!(runner.highlighted(), Some(0));
        runner.press(Button::Down);
        runner.press(Button::Down);
        assert_eq!(runner.press(Button::Down), Outcome::Nothing);
        assert_eq!(runner.highlighted(), Some(2));
    }

    #[test]
    fn a_category_is_a_list_of_its_own_and_back_returns() {
        let mut list = rows(2);
        list.insert(
            1,
            Row {
                category: "Sweet".into(),
                ..row("Cake")
            },
        );
        list.push(Row {
            category: "Sweet".into(),
            ..row("Pie")
        });
        let mut runner = Runner::new("Bakery", list, 0);
        let entries = runner.entries();
        assert_eq!(
            entries[1..],
            [
                Entry::Item(0),
                Entry::Category("Sweet".into()),
                Entry::Item(2)
            ]
        );
        runner.press(Button::Down);
        assert_eq!(runner.press(Button::Accept), Outcome::Page);
        assert_eq!(runner.entries()[0], Entry::Header("Sweet".into()));
        assert_eq!(runner.highlighted(), Some(1));
        runner.press(Button::Down);
        assert_eq!(runner.press(Button::Accept), Outcome::Chosen(3));
        assert_eq!(runner.press(Button::Back), Outcome::Page);
        assert_eq!(
            runner.entries()[runner.cursor],
            Entry::Category("Sweet".into())
        );
        assert_eq!(runner.press(Button::Back), Outcome::Closed);
        // Highlighting an item of a category opens its list.
        let runner = Runner::new("Bakery", runner.rows.clone(), 3);
        assert_eq!(runner.list.as_deref(), Some("Sweet"));
        assert_eq!(runner.highlighted(), Some(3));
    }

    #[test]
    fn a_disabled_row_is_shown_greyed_and_never_chosen() {
        let mut list = rows(2);
        list[0].disabled = true;
        let mut runner = Runner::new("Shop", list, 0);
        assert!(!runner.shown().0[1].enabled);
        assert!(!runner.shown().0[0].enabled);
        assert_eq!(runner.press(Button::Accept), Outcome::Nothing);
        runner.press(Button::Down);
        assert_eq!(runner.press(Button::Accept), Outcome::Chosen(1));
    }

    #[test]
    fn new_rows_keep_the_highlighted_item() {
        let mut runner = Runner::new("Shop", rows(25), 12);
        assert_eq!(runner.highlighted(), Some(12));
        runner.replace(rows(30));
        assert_eq!(runner.highlighted(), Some(12));
        runner.replace(rows(5));
        assert!(runner.highlighted().is_some());
        assert!(runner.cursor < runner.entries().len());
    }
}
