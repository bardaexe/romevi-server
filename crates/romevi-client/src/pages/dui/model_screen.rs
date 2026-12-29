// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The DUIs on game models' own screens (`dui:SetOnModelScreen`): which models each is claimed
//! for, as the in-game functions said it (the runtime checks the bounds and who may), handed to
//! the rest of the framework through `crate::platform::model_screen`. A claim goes with its
//! DUI.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use romevi_session::nui::dui::MAX_MODEL_SCREENS;
use romevi_session::packet::Page;

use super::{Memory, duis};
use crate::platform::model_screen::{self, Claim};

/// The claims by DUI.
static CLAIMS: Mutex<BTreeMap<u32, Claim>> = Mutex::new(BTreeMap::new());

fn claims() -> std::sync::MutexGuard<'static, BTreeMap<u32, Claim>> {
    CLAIMS.lock().unwrap_or_else(|e| e.into_inner())
}

/// The claims told to the rest of the framework.
fn publish(claims: &BTreeMap<u32, Claim>) {
    model_screen::set_claims(claims.values().cloned().collect());
}

/// What an in-game function said about a screen of the game's own: a model's
/// (`dui:SetOnModelScreen`), or the phone's; or about who has the player's hands (`dui:SetFocus`).
pub(crate) fn screen_page(page: Page) {
    match page {
        page @ Page::DuiModelScreen { .. } => model_page(page),
        Page::DuiFocus { id, focus, cursor } => crate::pages::host::view_focus(id, focus, cursor),
        other => super::phone::phone_page(other),
    }
}

/// `dui:SetOnModelScreen`: DUI `id`'s claim.
fn model_page(page: Page) {
    let Page::DuiModelScreen {
        id,
        models,
        index,
        used,
        hold,
    } = page
    else {
        return;
    };
    let mut claims = claims();
    claims.remove(&id);
    let resource = duis().get(&id).map(|dui| dui.resource.clone());
    if let Some(resource) = resource.filter(|_| !models.is_empty()) {
        // A model is one DUI's: it leaves the others.
        for claim in claims.values_mut() {
            claim.models.retain(|model| !models.contains(model));
        }
        claims.retain(|_, claim| !claim.models.is_empty());
        if claims.len() < MAX_MODEL_SCREENS {
            claims.insert(
                id,
                Claim {
                    dui: id,
                    models,
                    index,
                    resource,
                    used,
                    hold,
                },
            );
        }
    }
    publish(&claims);
}

/// DUI `id` is going: its claim goes with it.
pub(super) fn deleted(id: u32) {
    let mut claims = claims();
    if claims.remove(&id).is_some() {
        publish(&claims);
    }
}

/// The DUIs claimed for models' screens.
pub(super) fn claimed() -> BTreeSet<u32> {
    claims().keys().copied().collect()
}

/// The memory and size of DUI `id`, if it is claimed for a model and its page answers.
pub(crate) fn memory(id: u32) -> Option<(Arc<Memory>, (u32, u32))> {
    if !claims().contains_key(&id) {
        return None;
    }
    duis().get(&id).filter(|dui| !dui.held).map(|dui| {
        (
            Arc::clone(&dui.memory),
            (dui.picture.width, dui.picture.height),
        )
    })
}
