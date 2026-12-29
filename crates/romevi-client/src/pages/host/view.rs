// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages drawn into pictures of their own (DUIs, the app open in the phone), as the host is told
//! of them, and what the framework's list in the phone reads.

use romevi_nui::ipc::{PHONE_VIEW, ToHost};
use romevi_nui::launch;

use super::process::{Nui, nui, read};
use crate::pages::{console, phone_apps};

/// The answer to a page whose call was taken (HTTP's "ok").
const DONE: u16 = 200;

/// The `body` of a page's call that is for the server; none when it was for the framework itself,
/// which has it then: an app's page in the phone, and the field for the server's RCON password,
/// which no resource hears.
pub(super) fn not_ours(
    view: Option<u32>,
    (resource, name): (&str, &str),
    body: serde_json::Value,
) -> Option<serde_json::Value> {
    if resource == console::RESOURCE {
        console::called(name, body);
        return None;
    }
    if view == Some(PHONE_VIEW) && name.starts_with(phone_apps::CALLS) {
        phone_apps::called(resource, name, body);
        return None;
    }
    Some(body)
}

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
