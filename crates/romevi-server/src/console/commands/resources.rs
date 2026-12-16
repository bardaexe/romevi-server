// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Commands about resources (the rest are run by the resource worker).
use super::super::paint::{DIM, GREEN, RED, paint, say};
use crate::app::{Hub, catalog::State};

pub(super) fn resources(shared: &Hub) {
    let list = shared
        .console
        .read()
        .map(|c| c.resources.clone())
        .unwrap_or_default();
    if list.is_empty() {
        say(
            "No resources. Put them in the resources folder and add `ensure <name>` to server.cfg.",
        );
        return;
    }
    for r in list {
        let from = if r.from_portal {
            paint(DIM, " · from the portal")
        } else if let Some(category) = &r.category {
            paint(DIM, &format!(" · {category}"))
        } else {
            String::new()
        };
        match r.state {
            State::Running => say(&format!("  {} {}{from}", paint(GREEN, "●"), r.name)),
            State::Stopped => say(&format!(
                "  {} {}{from}",
                paint(DIM, "○"),
                paint(DIM, &r.name)
            )),
            State::Failed(why) => say(&format!(
                "  {} {}{from}  {}",
                paint(RED, "✗"),
                r.name,
                paint(RED, &why)
            )),
        }
    }
}
