// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages drawn into pictures of their own (DUIs, the app open in the phone), as the host is told
//! of them, and what the framework's list in the phone reads.

use std::io::Write;
use std::sync::atomic::Ordering;

use romevi_nui::ipc::{self, ToHost};
use romevi_nui::launch;

use super::process::{Nui, nui, read};

/// The answer to a page whose call was taken (HTTP's "ok").
const DONE: u16 = 200;

/// Call `id` of the page in the phone was taken here.
pub(super) fn taken(nui: &Nui, id: u64) {
    nui.send(ToHost::Reply {
        id,
        status: DONE,
        body: serde_json::Value::Null,
    });
}

/// A file of a page this game shows: the resource's own, or one of the framework's.
pub(crate) fn page_file(resource: &str, path: &str) -> Option<Vec<u8>> {
    read(nui()?, resource, path)
}

/// Tell the host on `output` whether anybody sees DUI `id`, as it is now; nothing for a DUI gone
/// or a host that does not understand the word.
pub(super) fn tell_seen(nui: &Nui, id: u32, output: &mut impl Write) -> std::io::Result<()> {
    if !nui.views_seen.load(Ordering::Acquire) {
        return Ok(());
    }
    match crate::pages::dui::watched::told(id) {
        Some(seen) => ipc::write(output, &ToHost::ViewSeen { view: id, seen }),
        None => Ok(()),
    }
}

/// The host's word to load DUI `id`, its memory handed to `host`; none for a DUI gone or left
/// out, or memory that cannot be handed (said in the log).
pub(super) fn view_for(host: &launch::Host, id: u32) -> Option<ToHost> {
    let crate::pages::dui::Wanted {
        resource,
        page,
        picture,
        turned,
        memory,
    } = crate::pages::dui::view(id)?;
    // A view sent to a host starts seen there.
    crate::pages::dui::watched::resent(id);
    match host.hand(memory.0.handle()) {
        Ok(frame) => Some(ToHost::View {
            view: id,
            resource,
            page,
            width: picture.width,
            height: picture.height,
            transparent: picture.transparent,
            fps: picture.fps,
            frame,
            turned,
        }),
        Err(error) => {
            tracing::warn!("{resource}: the page {page} cannot be drawn into the world: {error}");
            None
        }
    }
}
