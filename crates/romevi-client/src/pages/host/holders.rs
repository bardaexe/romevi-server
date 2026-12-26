// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who was given the keyboard and the mouse, in the order they were given: the pages over the
//! screen and the pages in the world (DUIs) in one row. The last one has them; once it gives them
//! back, the one before has them again. The frames' holder in the host keeps the same rule among
//! the screen's pages (`root.html`).

use std::collections::BTreeSet;

/// One that can be given the keyboard and the mouse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Holder {
    /// The page over the screen of this resource (or the framework's own page of this name).
    Page(String),
    /// The page of this DUI.
    View(u32),
}

/// Who has the player's hands now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Hands {
    #[default]
    Nobody,
    /// The pages over the screen: the keyboard, and with `cursor` the mouse.
    Screen { cursor: bool },
    /// The page of DUI `id`.
    View { id: u32, cursor: bool },
}

/// Those given the keyboard that have not given it back, the last first to have it, each with
/// whether it was given the mouse too.
#[derive(Default)]
pub(super) struct Holders(Vec<(Holder, bool)>);

impl Holders {
    /// `holder` is given the keyboard, and with `cursor` the mouse: it comes last.
    pub(super) fn give(&mut self, holder: Holder, cursor: bool) {
        self.take(&holder);
        self.0.push((holder, cursor));
    }

    /// `holder` gave them back, or went.
    pub(super) fn take(&mut self, holder: &Holder) {
        self.0.retain(|(held, _)| held != holder);
    }

    /// Take them from all that `these` says; who had them.
    pub(super) fn take_from(&mut self, these: impl Fn(&Holder) -> bool) -> Vec<Holder> {
        let (taken, kept) = std::mem::take(&mut self.0)
            .into_iter()
            .partition(|(holder, _)| these(holder));
        self.0 = kept;
        taken.into_iter().map(|(holder, _)| holder).collect()
    }

    /// The pages over the screen among them, in order.
    pub(super) fn pages(&self) -> impl DoubleEndedIterator<Item = (&str, bool)> {
        self.0.iter().filter_map(|(holder, cursor)| match holder {
            Holder::Page(name) => Some((name.as_str(), *cursor)),
            Holder::View(_) => None,
        })
    }

    /// Whether the page `name` was given the mouse; none when it was not given the keyboard.
    pub(super) fn page(&self, name: &str) -> Option<bool> {
        self.pages()
            .find(|(page, _)| *page == name)
            .map(|(_, cursor)| cursor)
    }

    /// Who has them now, of the pages `shown` and the DUIs whose page answers (`views`): the last
    /// given them. One of the framework's own pages (`ours`) goes before any DUI: the player
    /// must be able to answer it.
    pub(super) fn hands(
        &self,
        shown: &BTreeSet<String>,
        ours: &BTreeSet<&str>,
        views: &[u32],
    ) -> Hands {
        let mut pages = self.pages().filter(|(name, _)| shown.contains(*name));
        let screen = Hands::Screen {
            cursor: pages.any(|(_, cursor)| cursor),
        };
        if self.pages().any(|(name, _)| ours.contains(name)) {
            return screen;
        }
        self.0
            .iter()
            .rev()
            .find_map(|(holder, cursor)| match holder {
                Holder::Page(name) => shown.contains(name).then_some(screen),
                Holder::View(id) => views.contains(id).then_some(Hands::View {
                    id: *id,
                    cursor: *cursor,
                }),
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(name: &str) -> Holder {
        Holder::Page(name.into())
    }

    #[test]
    fn the_last_one_given_them_has_them_and_then_the_one_before_again() {
        let shown = BTreeSet::from(["chat".to_owned(), "ask".to_owned()]);
        let ours = BTreeSet::from(["ask"]);
        let mut holders = Holders::default();
        let hands = |holders: &Holders| holders.hands(&shown, &ours, &[3, 4]);
        assert_eq!(hands(&holders), Hands::Nobody);
        holders.give(Holder::View(3), true);
        assert_eq!(
            hands(&holders),
            Hands::View {
                id: 3,
                cursor: true
            }
        );
        // A chat opened meanwhile, then another resource's DUI.
        holders.give(page("chat"), false);
        assert_eq!(hands(&holders), Hands::Screen { cursor: false });
        holders.give(Holder::View(4), false);
        assert_eq!(
            hands(&holders),
            Hands::View {
                id: 4,
                cursor: false
            }
        );
        // The framework's own question goes before it, whichever was given them last.
        holders.give(page("ask"), true);
        holders.give(Holder::View(4), false);
        assert_eq!(hands(&holders), Hands::Screen { cursor: true });
        holders.take(&page("ask"));
        // Each gives them back: the one before has them again.
        holders.take(&Holder::View(4));
        assert_eq!(hands(&holders), Hands::Screen { cursor: false });
        holders.take(&page("chat"));
        assert_eq!(
            hands(&holders),
            Hands::View {
                id: 3,
                cursor: true
            }
        );
        // A page that is not there, or a DUI whose page does not answer, has nothing.
        holders.give(page("late"), true);
        holders.give(Holder::View(9), true);
        assert_eq!(
            hands(&holders),
            Hands::View {
                id: 3,
                cursor: true
            }
        );
        let views = holders.take_from(|holder| matches!(holder, Holder::View(_)));
        assert_eq!(views, [Holder::View(3), Holder::View(9)]);
        assert_eq!(holders.page("late"), Some(true));
        assert_eq!(hands(&holders), Hands::Nobody);
    }
}
