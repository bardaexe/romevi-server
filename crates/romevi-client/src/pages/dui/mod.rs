// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pages drawn into the world (DUIs): a resource's page (one of its `dui_pages`) drawn by the
//! pages' host into a picture of its own, and that picture drawn on surfaces in the world.
//!
//! In-game functions make them (`Dui.Create` and the rest, `romevi_session::packet::Page`'s
//! `Dui*` words); this module keeps them: each DUI's shared memory (made here at its size and
//! handed to the host, `crate::pages::host`), its surfaces, and the camera the game draws from
//! (`romevi_game::viewport`; [`camera`], read in the framework's tick, where that does not
//! read). `crate::pages::compose` draws the surfaces into the game's own picture of the world, under
//! its HUD and the pages over the screen (`crate::pages::compose::scene`), and leaves out what something nearer to the camera hides
//! (`crate::pages::compose::depth`). One DUI may be on the
//! game phone's own screen instead ([`phone()`], drawn by `crate::pages::compose::phone_screen`),
//! and DUIs on game models' own screens ([`model_screen`]). The host paints a DUI nobody sees
//! rarely ([`watched`]).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use romevi_nui::ipc::PHONE_VIEW;
use romevi_nui::shm::Shared;
use romevi_session::nui::dui::{MAX_SURFACES, Picture, Quad};

mod camera;
mod hands;
pub(crate) mod model_screen;
mod phone;
mod seen;
pub(crate) mod space;
pub(crate) mod watched;

pub(crate) use hands::{Spot, pointed};
pub(crate) use phone::{app_answers, close_app, on_phone, open_app};
pub(crate) use seen::{Drawn, drawn, seen_from};

/// A DUI's shared memory: the host writes its picture, the drawing thread reads it.
pub(crate) struct Memory(pub(crate) Shared);

// SAFETY: the shared picture is plain memory behind atomics (its sequence protocol), and the
// mapping lives as long as this does.
unsafe impl Send for Memory {}
// SAFETY: as above.
unsafe impl Sync for Memory {}

/// One DUI of this game.
pub(crate) struct Dui {
    pub(crate) resource: String,
    pub(crate) page: String,
    pub(crate) picture: Picture,
    pub(crate) memory: Arc<Memory>,
    /// Its page lies on its side in the picture (an app of the phone held sideways).
    pub(crate) turned: bool,
    surfaces: BTreeMap<String, Quad>,
    /// Its page stopped answering: it is not drawn, and a new host does not load it.
    held: bool,
    /// Whether anybody sees it, as the host was told.
    watched: watched::Watched,
}

static DUIS: Mutex<BTreeMap<u32, Dui>> = Mutex::new(BTreeMap::new());

/// The last frame's width per unit of height, as bits of an `f32` (0: no frame yet).
static ASPECT: AtomicU32 = AtomicU32::new(0);

fn duis() -> std::sync::MutexGuard<'static, BTreeMap<u32, Dui>> {
    DUIS.lock().unwrap_or_else(|e| e.into_inner())
}

/// `Dui.Create`: DUI `id` of `resource` shows `page`. Its memory is made here, and the host is
/// told to load the page into it.
pub(crate) fn create(id: u32, resource: String, page: String, picture: Picture) {
    make(id, (resource, page), picture, false);
}

/// Page `page` of a resource drawn as DUI `id`, on its side with `turned`.
fn make(id: u32, (resource, page): (String, String), picture: Picture, turned: bool) {
    if let Some(problem) = picture.problem() {
        tracing::warn!("{resource}: a page for the world was not made: {problem}");
        return;
    }
    let memory = match Shared::create_sized(picture.width, picture.height) {
        Ok(memory) => Arc::new(Memory(memory)),
        Err(error) => {
            tracing::warn!("{resource}: no memory for the page {page} in the world: {error}");
            return;
        }
    };
    let dui = Dui {
        resource,
        page,
        picture,
        memory,
        turned,
        surfaces: BTreeMap::new(),
        held: false,
        watched: watched::Watched::default(),
    };
    if let Some(old) = duis().insert(id, dui) {
        tracing::warn!(
            "{}: a page in the world was made again under its number",
            old.resource
        );
    }
    crate::pages::host::view(id);
}

/// `dui:AddQuad`: the DUI shows on this quad too (the same name again moves it).
pub(crate) fn surface(id: u32, name: String, quad: Quad) {
    if let Some(dui) = duis().get_mut(&id)
        && (dui.surfaces.contains_key(&name) || dui.surfaces.len() < MAX_SURFACES)
        && quad.problem().is_none()
    {
        dui.surfaces.insert(name, quad);
    }
}

/// `dui:Send`: a message for the DUI's page.
pub(crate) fn message(id: u32, data: serde_json::Value) {
    let resource = duis().get(&id).map(|dui| dui.resource.clone());
    if let Some(resource) = resource {
        crate::pages::host::view_message(id, resource, data);
    }
}

/// `dui:Delete`, or its run ended: it goes from the world and from the host.
pub(crate) fn delete(id: u32) {
    phone::deleted(id);
    model_screen::deleted(id);
    if duis().remove(&id).is_some() {
        crate::pages::host::view_close(id);
    }
}

/// The resource's code in this game is gone: its DUIs go. The page of the phone's open app is not
/// that code's: it goes with the app.
pub(crate) fn release(resource: &str) {
    let gone: Vec<u32> = duis()
        .iter()
        .filter(|(id, dui)| dui.resource == resource && **id != PHONE_VIEW)
        .map(|(id, _)| *id)
        .collect();
    for id in gone {
        delete(id);
    }
}

/// The in-game functions start over: every DUI of theirs goes.
pub(crate) fn clear() {
    let gone: Vec<u32> = duis().keys().copied().collect();
    gone.into_iter()
        .filter(|id| *id != PHONE_VIEW)
        .for_each(delete);
}

/// Whether a DUI is kept (a switch's census).
pub(crate) fn any() -> bool {
    !duis().is_empty()
}

/// What the host needs to load a DUI.
pub(crate) struct Wanted {
    pub(crate) resource: String,
    pub(crate) page: String,
    pub(crate) picture: Picture,
    pub(crate) turned: bool,
    pub(crate) memory: Arc<Memory>,
}

/// What the host needs to load DUI `id` (not one left out).
pub(crate) fn view(id: u32) -> Option<Wanted> {
    duis().get(&id).filter(|dui| !dui.held).map(|dui| Wanted {
        resource: dui.resource.clone(),
        page: dui.page.clone(),
        picture: dui.picture,
        turned: dui.turned,
        memory: Arc::clone(&dui.memory),
    })
}

/// The DUIs a host just started loads.
pub(crate) fn live() -> Vec<u32> {
    duis()
        .iter()
        .filter(|(_, dui)| !dui.held)
        .map(|(id, _)| *id)
        .collect()
}

/// DUI `id`'s page stopped answering: it is left out from now on. Whether it was not already.
pub(crate) fn hold(id: u32) -> bool {
    duis()
        .get_mut(&id)
        .is_some_and(|dui| !std::mem::replace(&mut dui.held, true))
}

/// The framework's tick: the camera, read while a DUI has a surface, and what ends a DUI's focus.
pub(crate) fn tick(game: &crate::game::Game) {
    let shown = duis()
        .values()
        .any(|dui| !dui.held && !dui.surfaces.is_empty());
    crate::pages::compose::follow_depth(shown);
    if shown {
        let aspect = f32::from_bits(ASPECT.load(Ordering::Acquire));
        camera::read(game, (aspect > 0.0).then_some(aspect));
    } else {
        camera::forget();
    }
    hands::tick(game);
    watched::tick(std::time::Instant::now());
}
