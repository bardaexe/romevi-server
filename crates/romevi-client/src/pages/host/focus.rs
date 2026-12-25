// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages' hold on the mouse and keyboard, and letting it go.

use std::{collections::BTreeSet, sync::atomic::Ordering};

use romevi_nui::{ipc::ToHost, shm::Shared};

use super::input::ESCAPE_HOLD;
use super::process::{Nui, nui};

/// No page has the focus any more (the connection was lost: the server starts over).
pub fn release_focus() {
    let Some(nui) = nui() else { return };
    let focused: Vec<String> = nui
        .focus
        .lock()
        .map(|mut focus| std::mem::take(&mut *focus).into_keys().collect())
        .unwrap_or_default();
    nui.refocus();
    for resource in focused {
        nui.send(ToHost::Focus {
            resource,
            focus: false,
            cursor: false,
        });
    }
}

impl Nui {
    /// Who has the keyboard and the mouse, worked out again: a page given them that is not shown
    /// (still on its way, left out) holds nothing until it is.
    pub(super) fn refocus(&self) {
        let shown = self.shown();
        let (keys, cursor) = self
            .focus
            .lock()
            .map(|focus| {
                let mut held = focus.iter().filter(|(name, _)| shown.contains(*name));
                let keys = held.clone().next().is_some();
                (keys, held.any(|(_, cursor)| *cursor))
            })
            .unwrap_or_default();
        self.keys.store(keys, Ordering::Release);
        self.cursor.store(cursor, Ordering::Release);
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
        if let Ok(builtins) = self.builtins.lock() {
            shown.extend(builtins.keys().map(|name| (*name).to_owned()));
        }
        shown
    }

    /// `resource`'s page was just told to the host, as a new one: the keyboard and mouse it was
    /// given, given again. None when it has none.
    pub(super) fn focus_again(&self, resource: &str) -> Option<ToHost> {
        let cursor = *self.focus.lock().ok()?.get(resource)?;
        Some(ToHost::Focus {
            resource: resource.to_owned(),
            focus: true,
            cursor,
        })
    }

    /// The pages that were given the keyboard, as a host just started is told.
    pub(super) fn holders(&self) -> Vec<ToHost> {
        let holders: Vec<String> = self
            .focus
            .lock()
            .map(|focus| focus.keys().cloned().collect())
            .unwrap_or_default();
        holders
            .iter()
            .filter_map(|page| self.focus_again(page))
            .collect()
    }

    /// Whether a page has the keyboard or the mouse.
    pub(super) fn focused(&self) -> bool {
        self.keys.load(Ordering::Acquire) || self.cursor.load(Ordering::Acquire)
    }

    /// The player held Escape: the server's pages let go of the keyboard and mouse now, and
    /// the server is told which ([`released`]). The framework's own pages keep theirs.
    pub(super) fn let_go(&self) {
        self.take_back(&format!("Escape held {} s", ESCAPE_HOLD.as_secs()));
    }

    /// For `why`, the server's pages let go of the keyboard and mouse, and the server is told.
    pub(super) fn take_back(&self, why: &str) {
        let builtins: BTreeSet<&str> = self
            .builtins
            .lock()
            .map(|builtins| builtins.keys().copied().collect())
            .unwrap_or_default();
        let resources: Vec<String> = self
            .focus
            .lock()
            .map(|mut focus| {
                let resources: Vec<String> = focus
                    .keys()
                    .filter(|resource| !builtins.contains(resource.as_str()))
                    .cloned()
                    .collect();
                for resource in &resources {
                    focus.remove(resource);
                }
                resources
            })
            .unwrap_or_default();
        if resources.is_empty() {
            return;
        }
        self.refocus();
        tracing::info!(
            "{why}: the keyboard and mouse were taken back from the page of {} ({} key presses \
             were sent to it)",
            resources.join(", "),
            self.pressed.load(Ordering::Acquire)
        );
        for resource in &resources {
            self.send(ToHost::Focus {
                resource: resource.clone(),
                focus: false,
                cursor: false,
            });
        }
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
