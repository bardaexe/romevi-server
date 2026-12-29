// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server and the pages say to each other: pages shown and unloaded, the server's words,
//! the pages' callbacks.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use romevi_link::nui_cache::Page;
use romevi_nui::ipc::{PHONE_VIEW, Press, ToHost};
use romevi_session::{
    packet::{ToClient, ToServer},
    resource::hash,
};

use super::holders::{Grip, Holder};
use super::process::{Out, Shown, nui};

/// The most page callbacks taken at once.
const CALLBACKS_AT_ONCE: usize = 16;

/// Show a page, downloaded. Its server is named by where its files are kept (each server
/// has a cache folder of its own), so that its address, and its storage, are the server's.
pub fn page(page: &Page) {
    let Some(nui) = nui() else { return };
    let server = format!("s{}", &hash(page.root().to_string_lossy().as_bytes())[..16]);
    let shown = Shown {
        page: page.clone(),
        server,
        held: false,
    };
    if let Ok(mut pages) = nui.pages.lock() {
        pages.insert(page.resource.clone(), shown);
    }
    nui.refocus();
    // The supervisor shows it, or starts the host again with the network it lists sites for:
    // once for all the pages that arrive in a row.
    nui.out(Out::Page(page.resource.clone()));
}

/// The resource stopped, or the game left the server: its page goes, with its focus.
pub fn unload(resource: &str) {
    let Some(nui) = nui() else { return };
    if let Ok(mut pages) = nui.pages.lock() {
        pages.remove(resource);
    }
    if let Ok(mut focus) = nui.focus.holders.lock() {
        focus.take(&Holder::Page(resource.to_owned()));
    }
    nui.refocus();
    nui.send(ToHost::Unload {
        resource: resource.to_owned(),
    });
}

/// The pages that list sites are shown again: the player's answers changed which they reach
/// (a yes given, or taken back in the launcher). As a page that changed, each is loaded again,
/// and the host is started again with the network when the one running has none.
pub(crate) fn reshow_with_sites() {
    let Some(nui) = nui() else { return };
    let listing: Vec<String> = nui
        .pages
        .lock()
        .map(|pages| {
            pages
                .iter()
                .filter(|(_, shown)| !shown.held && !shown.page.index.sites.is_empty())
                .map(|(resource, _)| resource.clone())
                .collect()
        })
        .unwrap_or_default();
    for resource in listing {
        nui.out(Out::Page(resource));
    }
}

/// DUI `id` was made ([`crate::pages::dui`]): the host loads its page into its memory.
pub(crate) fn view(id: u32) {
    if let Some(nui) = nui() {
        nui.out(Out::View(id));
    }
}

/// A message for DUI `id`'s page (`dui:Send`).
pub(crate) fn view_message(id: u32, resource: String, data: serde_json::Value) {
    if let Some(nui) = nui() {
        nui.send(ToHost::Message {
            resource,
            data,
            view: Some(id),
        });
    }
}

/// A button of the phone, for the page of the app open in it.
pub(crate) fn press(press: Press) {
    if let Some(nui) = nui() {
        nui.send(ToHost::Press {
            view: PHONE_VIEW,
            press,
        });
    }
}

/// DUI `id` went: the host unloads its page and lets its memory go, and it has no focus.
pub(crate) fn view_close(id: u32) {
    if let Some(nui) = nui() {
        if let Ok(mut focus) = nui.focus.holders.lock() {
            focus.take(&Holder::View(id));
        }
        nui.refocus();
        nui.send(ToHost::ViewClose { view: id });
    }
}

/// Whether anybody sees DUI `id` changed ([`crate::pages::dui::watched`]): the host is told.
pub(crate) fn view_seen(id: u32) {
    if let Some(nui) = nui() {
        nui.out(Out::Seen(id));
    }
}

/// Whether the host running understands the word of whether anybody sees a DUI.
pub(crate) fn hears_views_seen() -> bool {
    nui().is_some_and(|nui| nui.views_seen.load(Ordering::Acquire))
}

/// The pages shown now (or left out), and their versions.
pub fn pages() -> BTreeMap<String, String> {
    nui()
        .and_then(|nui| {
            nui.pages.lock().ok().map(|pages| {
                pages
                    .iter()
                    .map(|(resource, shown)| (resource.clone(), shown.page.version.clone()))
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// What the server said to a page. `false`: not for pages.
pub fn deliver(packet: ToClient) -> bool {
    let Some(nui) = nui() else {
        return matches!(
            packet,
            ToClient::NuiMessage { .. } | ToClient::NuiFocus { .. } | ToClient::NuiReply { .. }
        );
    };
    match packet {
        ToClient::NuiMessage { resource, data } => nui.send(ToHost::Message {
            resource,
            data,
            view: None,
        }),
        ToClient::NuiFocus {
            resource,
            focus,
            cursor,
        } => {
            if let Ok(mut focused) = nui.focus.holders.lock() {
                if focus {
                    nui.pressed.store(0, Ordering::Release);
                }
                let grip = Grip {
                    keys: focus,
                    cursor,
                };
                focused.give(Holder::Page(resource.clone()), grip);
            }
            nui.refocus();
            nui.send(ToHost::Focus {
                resource,
                focus,
                cursor,
            });
        }
        ToClient::NuiReply { id, status, body } => {
            crate::pages::stats::answered(id);
            nui.send(ToHost::Reply { id, status, body });
        }
        _ => return false,
    }
    true
}

/// The callbacks the pages made since the last call, for the server.
pub fn callbacks() -> Vec<ToServer> {
    let Some(nui) = nui() else { return Vec::new() };
    let taken: Vec<ToServer> = nui
        .callbacks
        .lock()
        .map(|callbacks| callbacks.try_iter().take(CALLBACKS_AT_ONCE).collect())
        .unwrap_or_default();
    nui.waiting.taken(taken.len());
    taken
}

/// Whether a page made a callback not yet taken: the session sends it before its next turn.
pub fn callbacks_waiting() -> bool {
    nui().is_some_and(|nui| nui.waiting.any())
}

/// How many callbacks the pages made that [`callbacks`] has not taken yet. Counted up before a
/// callback is queued and down once it is taken, so it is never below the queue's length.
#[derive(Default)]
pub(super) struct Waiting(AtomicUsize);

impl Waiting {
    /// A callback is about to be queued.
    pub(super) fn heard(&self) {
        self.0.fetch_add(1, Ordering::AcqRel);
    }

    /// `count` callbacks were taken from the queue (or one could not be queued).
    pub(super) fn taken(&self, count: usize) {
        let _ = self
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |waiting| {
                Some(waiting.saturating_sub(count))
            });
    }

    /// Whether any waits.
    pub(super) fn any(&self) -> bool {
        self.0.load(Ordering::Acquire) > 0
    }
}

/// The server could not be asked: answer the page so it does not hang.
pub fn fail(id: u64, status: u16, reason: &str) {
    let _ = deliver(ToClient::NuiReply {
        id,
        status,
        body: serde_json::json!({ "error": reason }),
    });
}

/// The game presents a frame, a generated one or its own: said to a host that wants to hear of them.
pub fn presented() {
    if let Some(nui) = nui()
        && nui.picture.frames_wanted()
    {
        nui.send(ToHost::Frame {
            at: romevi_nui::shm::clock(),
        });
    }
}

/// A host that ended wants to hear of no frame any more.
pub(super) struct Ends<'a>(pub(super) &'a romevi_nui::shm::Shared);

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        self.0.want_frames(false);
    }
}
