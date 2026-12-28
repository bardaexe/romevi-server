// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages' hold on the mouse and keyboard, and letting it go.

use std::{
    collections::BTreeSet,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use romevi_nui::{ipc::ToHost, shm::Shared};

use super::holders::{Grip, Hands, Holder, Holders};
use super::input::ESCAPE_HOLD;
use super::process::{Nui, nui};

/// No DUI: they are numbered from 1.
const NO_VIEW: u32 = 0;

/// Who was given the keyboard and the mouse, and who has them now ([`Nui::refocus`]).
#[derive(Default)]
pub(super) struct Focus {
    pub(super) holders: Mutex<Holders>,
    /// A page has the keyboard.
    pub(super) keys: AtomicBool,
    /// A page has the mouse (a page over the screen may have it without the keyboard).
    pub(super) cursor: AtomicBool,
    /// The DUI whose page it is; [`NO_VIEW`] when it is one over the screen, or nobody's.
    view: AtomicU32,
    /// Whether the scripts' wishes for the focus of a page in the world are heard.
    deaf: Mutex<Deaf>,
}

/// No page has the focus any more, over the screen or in the world (the connection was lost: the
/// server starts over).
pub fn release_focus() {
    let Some(nui) = nui() else { return };
    let given = nui.take_from(|_| true);
    nui.tell_pages(&given);
}

/// `dui:SetFocus`: the page of DUI `id` is given the keyboard, and with `cursor` the mouse, or
/// gives them back.
pub(crate) fn view_focus(id: u32, focus: bool, cursor: bool) {
    if let Some(nui) = nui() {
        nui.view_focus(id, focus, cursor, Instant::now());
    }
}

/// The DUI whose page has the player's hands now.
pub(crate) fn focused_view() -> Option<u32> {
    nui().and_then(Nui::focused_view)
}

/// For `why`, the pages in the world let go of the keyboard and the mouse.
pub(crate) fn take_from_views(why: &str) {
    if let Some(nui) = nui() {
        nui.take_from_views(why, Instant::now());
    }
}

/// For how long after the player was given the keyboard and the mouse back a script's wish for
/// them is not heard; each such wish begins it anew. A script that asks again every frame would
/// hold the player for good, and one that asks at a key press is heard.
pub(super) const DEAF: Duration = Duration::from_millis(500);

/// Until when the scripts' wishes for the focus of a page in the world are not heard ([`DEAF`]).
#[derive(Default)]
pub(super) struct Deaf(Option<Instant>);

impl Deaf {
    fn begin(&mut self, now: Instant) {
        self.0 = Some(now + DEAF);
    }

    /// Whether a wish at `now` is heard.
    pub(super) fn hears(&mut self, now: Instant) -> bool {
        if self.0.is_some_and(|until| now < until) {
            self.begin(now);
            return false;
        }
        self.0 = None;
        true
    }
}

impl Nui {
    /// Who has the keyboard and the mouse, worked out again: a page given them that is not shown
    /// (still on its way, left out) holds nothing until it is.
    pub(super) fn refocus(&self) {
        let shown = self.shown();
        let ours = self.ours();
        let views = crate::pages::dui::live();
        let hands = self
            .focus
            .holders
            .lock()
            .map(|focus| focus.hands(&shown, &ours, &views))
            .unwrap_or_default();
        let (keys, cursor, view) = match hands {
            Hands::Nobody => (false, false, NO_VIEW),
            Hands::Screen { keys, cursor } => (keys, cursor, NO_VIEW),
            Hands::View { id, cursor } => (true, cursor, id),
        };
        self.focus.view.store(view, Ordering::Release);
        self.focus.keys.store(keys, Ordering::Release);
        self.focus.cursor.store(cursor, Ordering::Release);
    }

    /// The DUI whose page has them, if it is one's.
    pub(super) fn focused_view(&self) -> Option<u32> {
        Some(self.focus.view.load(Ordering::Acquire)).filter(|view| *view != NO_VIEW)
    }

    /// [`view_focus`], at `now`.
    pub(super) fn view_focus(&self, id: u32, focus: bool, cursor: bool, now: Instant) {
        if focus && !self.focus.deaf.lock().is_ok_and(|mut deaf| deaf.hears(now)) {
            return;
        }
        if let Ok(mut holders) = self.focus.holders.lock() {
            if focus {
                holders.give(Holder::View(id), Grip::keys(cursor));
            } else {
                holders.take(&Holder::View(id));
            }
        }
        self.refocus();
    }

    /// [`take_from_views`], at `now`.
    pub(super) fn take_from_views(&self, why: &str, now: Instant) {
        let taken = self.take_from(|holder| matches!(holder, Holder::View(_)));
        self.views_let_go(why, &taken, now);
    }

    /// The pages in the world among `taken` lost the focus for `why`: said, and no script of
    /// theirs takes it again at once.
    fn views_let_go(&self, why: &str, taken: &[Holder], now: Instant) {
        for holder in taken {
            if let Holder::View(id) = holder {
                tracing::info!(
                    "{why}: the keyboard and mouse were taken back from the page in the world \
                     (DUI {id})"
                );
                if let Ok(mut deaf) = self.focus.deaf.lock() {
                    deaf.begin(now);
                }
            }
        }
    }

    /// The focus taken from `these`; who had it.
    fn take_from(&self, these: impl Fn(&Holder) -> bool) -> Vec<Holder> {
        let taken = self
            .focus
            .holders
            .lock()
            .map(|mut focus| focus.take_from(these))
            .unwrap_or_default();
        if !taken.is_empty() {
            self.refocus();
        }
        taken
    }

    /// The pages over the screen among `taken` are told that they lost the focus; which they are.
    /// (A page in the world is told by the next poll, `super::input`.)
    fn tell_pages(&self, taken: &[Holder]) -> Vec<String> {
        let pages: Vec<String> = taken
            .iter()
            .filter_map(|holder| match holder {
                Holder::Page(name) => Some(name.clone()),
                Holder::View(_) => None,
            })
            .collect();
        for resource in &pages {
            self.send(ToHost::Focus {
                resource: resource.clone(),
                focus: false,
                cursor: false,
            });
        }
        pages
    }

    /// The framework's own pages, by name.
    fn ours(&self) -> BTreeSet<&'static str> {
        self.builtins
            .lock()
            .map(|builtins| builtins.keys().copied().collect())
            .unwrap_or_default()
    }

    /// The pages the host shows or is told to show: the resources' that are not left out, and the
    /// framework's own.
    fn shown(&self) -> BTreeSet<String> {
        let mut shown: BTreeSet<String> = self
            .pages
            .lock()
            .map(|pages| {
                let shown = pages.iter().filter(|(_, page)| !page.held);
                shown.map(|(name, _)| name.clone()).collect()
            })
            .unwrap_or_default();
        shown.extend(self.ours().into_iter().map(str::to_owned));
        shown
    }

    /// `resource`'s page was just told to the host, as a new one: the keyboard and mouse it was
    /// given, given again. None when it has none.
    pub(super) fn focus_again(&self, resource: &str) -> Option<ToHost> {
        let grip = self.focus.holders.lock().ok()?.page(resource)?;
        Some(ToHost::Focus {
            resource: resource.to_owned(),
            focus: grip.keys,
            cursor: grip.cursor,
        })
    }

    /// The pages that were given the keyboard or the mouse, as a host just started is told.
    pub(super) fn holders(&self) -> Vec<ToHost> {
        let holders: Vec<String> = self
            .focus
            .holders
            .lock()
            .map(|focus| focus.pages().map(|(name, _)| name.to_owned()).collect())
            .unwrap_or_default();
        holders
            .iter()
            .filter_map(|page| self.focus_again(page))
            .collect()
    }

    /// Whether a page has the keyboard or the mouse.
    pub(super) fn focused(&self) -> bool {
        self.focus.keys.load(Ordering::Acquire) || self.focus.cursor.load(Ordering::Acquire)
    }

    /// The player held Escape: the server's pages let go of the keyboard and mouse now, those in
    /// the world too, and the server is told which of the others ([`released`]). The framework's
    /// own pages keep theirs.
    pub(super) fn let_go(&self, now: Instant) {
        self.take_back(&format!("Escape held {} s", ESCAPE_HOLD.as_secs()), now);
    }

    /// For `why`, the server's pages let go of the keyboard and mouse, and the server is told.
    pub(super) fn take_back(&self, why: &str, now: Instant) {
        let ours = self.ours();
        let taken = self.take_from(
            |holder| !matches!(holder, Holder::Page(name) if ours.contains(name.as_str())),
        );
        self.views_let_go(why, &taken, now);
        let resources = self.tell_pages(&taken);
        if resources.is_empty() {
            return;
        }
        tracing::info!(
            "{why}: the keyboard and mouse were taken back from the page of {} ({} key presses \
             were sent to it)",
            resources.join(", "),
            self.pressed.load(Ordering::Acquire)
        );
        if let Ok(mut released) = self.released.lock() {
            released.extend(resources);
        }
    }
}

/// The resources whose page the player took the keyboard and mouse back from (holding Escape)
/// since the last call, for the server.
pub fn released() -> Vec<String> {
    nui()
        .and_then(|nui| {
            nui.released
                .lock()
                .ok()
                .map(|mut r| std::mem::take(&mut *r))
        })
        .unwrap_or_default()
}

/// The pages' picture, for `crate::pages::compose` to draw; `None` without a host.
pub fn picture() -> Option<&'static Shared> {
    nui().map(|nui| &nui.picture)
}

/// Whether a page has the focus (then the pages are drawn even when nothing on them shows).
pub fn focused() -> bool {
    nui().is_some_and(Nui::focused)
}
