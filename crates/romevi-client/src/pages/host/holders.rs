// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who was given the keyboard or the mouse, in the order they were given: the pages over the
//! screen and the pages in the world (DUIs) in one row. The last one has them; once it gives them
//! back, the one before has them again. A page over the screen may be given the mouse alone: the
//! player keeps the keyboard and walks while they point at it. The frames' holder in the host keeps
//! the same rule among the screen's pages (`root.html`).

use std::collections::BTreeSet;

/// One that can be given the keyboard and the mouse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Holder {
    /// The page over the screen of this resource (or the framework's own page of this name).
    Page(String),
    /// The page of this DUI.
    View(u32),
}

/// What one holder was given: the keyboard, the mouse, or both. A page in the world is always
/// given the keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Grip {
    pub(super) keys: bool,
    pub(super) cursor: bool,
}

impl Grip {
    /// Given the keyboard, and with `cursor` the mouse.
    pub(super) fn keys(cursor: bool) -> Grip {
        Grip { keys: true, cursor }
    }

    /// Given neither: nothing is held.
    fn empty(self) -> bool {
        !self.keys && !self.cursor
    }
}

/// Who has the player's hands now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Hands {
    #[default]
    Nobody,
    /// The pages over the screen: with `keys` the keyboard, with `cursor` the mouse.
    Screen { keys: bool, cursor: bool },
    /// The page of DUI `id`: the keyboard, and with `cursor` the mouse.
    View { id: u32, cursor: bool },
}

/// Those given the keyboard or the mouse that have not given them back, the last first to have
/// them, each with what it was given.
#[derive(Default)]
pub(super) struct Holders(Vec<(Holder, Grip)>);

impl Holders {
    /// `holder` is given what `grip` says: it comes last. Given nothing, it gives them back.
    pub(super) fn give(&mut self, holder: Holder, grip: Grip) {
        self.take(&holder);
        if !grip.empty() {
            self.0.push((holder, grip));
        }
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
    pub(super) fn pages(&self) -> impl DoubleEndedIterator<Item = (&str, Grip)> {
        self.0.iter().filter_map(|(holder, grip)| match holder {
            Holder::Page(name) => Some((name.as_str(), *grip)),
            Holder::View(_) => None,
        })
    }

    /// What the page `name` was given; none when it was given nothing.
    pub(super) fn page(&self, name: &str) -> Option<Grip> {
        self.pages()
            .find(|(page, _)| *page == name)
            .map(|(_, grip)| grip)
    }

    /// Who has them now, of the pages `shown` and the DUIs whose page answers (`views`): the last
    /// given them. One of the framework's own pages (`ours`) goes before any DUI: the player
    /// must be able to answer it. The pages over the screen have the keyboard when one of those
    /// shown was given it, and the mouse when one was given that.
    pub(super) fn hands(
        &self,
        shown: &BTreeSet<String>,
        ours: &BTreeSet<&str>,
        views: &[u32],
    ) -> Hands {
        let pages = self.pages().filter(|(name, _)| shown.contains(*name));
        let (keys, cursor) = pages.fold((false, false), |(keys, cursor), (_, grip)| {
            (keys || grip.keys, cursor || grip.cursor)
        });
        let screen = Hands::Screen { keys, cursor };
        if self.pages().any(|(name, _)| ours.contains(name)) {
            return screen;
        }
        self.0
            .iter()
            .rev()
            .find_map(|(holder, grip)| match holder {
                Holder::Page(name) => shown.contains(name).then_some(screen),
                Holder::View(id) => views.contains(id).then_some(Hands::View {
                    id: *id,
                    cursor: grip.cursor,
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
        holders.give(Holder::View(3), Grip::keys(true));
        assert_eq!(
            hands(&holders),
            Hands::View {
                id: 3,
                cursor: true
            }
        );
        // A chat opened meanwhile, then another resource's DUI.
        holders.give(page("chat"), Grip::keys(false));
        assert_eq!(
            hands(&holders),
            Hands::Screen {
                keys: true,
                cursor: false
            }
        );
        holders.give(Holder::View(4), Grip::keys(false));
        assert_eq!(
            hands(&holders),
            Hands::View {
                id: 4,
                cursor: false
            }
        );
        // The framework's own question goes before it, whichever was given them last.
        holders.give(page("ask"), Grip::keys(true));
        holders.give(Holder::View(4), Grip::keys(false));
        assert_eq!(
            hands(&holders),
            Hands::Screen {
                keys: true,
                cursor: true
            }
        );
        holders.take(&page("ask"));
        // Each gives them back: the one before has them again.
        holders.take(&Holder::View(4));
        assert_eq!(
            hands(&holders),
            Hands::Screen {
                keys: true,
                cursor: false
            }
        );
        holders.take(&page("chat"));
        assert_eq!(
            hands(&holders),
            Hands::View {
                id: 3,
                cursor: true
            }
        );
        // A page that is not there, or a DUI whose page does not answer, has nothing.
        holders.give(page("late"), Grip::keys(true));
        holders.give(Holder::View(9), Grip::keys(true));
        assert_eq!(
            hands(&holders),
            Hands::View {
                id: 3,
                cursor: true
            }
        );
        let views = holders.take_from(|holder| matches!(holder, Holder::View(_)));
        assert_eq!(views, [Holder::View(3), Holder::View(9)]);
        assert_eq!(holders.page("late"), Some(Grip::keys(true)));
        assert_eq!(hands(&holders), Hands::Nobody);
    }

    /// The mouse alone, with no keyboard.
    const MOUSE: Grip = Grip {
        keys: false,
        cursor: true,
    };

    #[test]
    fn a_page_may_have_the_mouse_alone_and_the_one_before_has_it_again_once_it_gives_it_back() {
        let shown = BTreeSet::from(["map".to_owned(), "chat".to_owned()]);
        let ours = BTreeSet::new();
        let mut holders = Holders::default();
        let hands = |holders: &Holders| holders.hands(&shown, &ours, &[]);
        holders.give(page("map"), MOUSE);
        assert_eq!(
            hands(&holders),
            Hands::Screen {
                keys: false,
                cursor: true
            }
        );
        assert_eq!(holders.page("map"), Some(MOUSE));
        // A chat takes the keyboard meanwhile: the pages have both.
        holders.give(page("chat"), Grip::keys(false));
        assert_eq!(
            hands(&holders),
            Hands::Screen {
                keys: true,
                cursor: true
            }
        );
        // The map gives the mouse back: the chat keeps the keyboard alone.
        holders.give(page("map"), Grip::default());
        assert_eq!(holders.page("map"), None);
        assert_eq!(
            hands(&holders),
            Hands::Screen {
                keys: true,
                cursor: false
            }
        );
    }

    #[test]
    fn a_page_given_the_mouse_alone_over_a_dui_has_it_until_it_gives_it_back() {
        let shown = BTreeSet::from(["map".to_owned()]);
        let ours = BTreeSet::new();
        let mut holders = Holders::default();
        let hands = |holders: &Holders| holders.hands(&shown, &ours, &[3]);
        holders.give(Holder::View(3), Grip::keys(true));
        holders.give(page("map"), MOUSE);
        assert_eq!(
            hands(&holders),
            Hands::Screen {
                keys: false,
                cursor: true
            }
        );
        holders.take(&page("map"));
        assert_eq!(
            hands(&holders),
            Hands::View {
                id: 3,
                cursor: true
            }
        );
    }
}
