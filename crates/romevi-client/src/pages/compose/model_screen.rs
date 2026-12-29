// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! DUIs on game models' own screens (`dui:SetOnModelScreen`), the drawing's side.
//!
//! The world's step (`crate::world::model_screens`) says which of the game's script render
//! targets are live, their sizes, and which DUI each confirmed one is for. A view the game makes
//! of a 2D render-target texture whose size is that of exactly one live target is a
//! **candidate** for it ([`matched`]): its resource is kept referenced (so its address is no
//! other's meanwhile) and the view's handle and description kept, at most
//! [`TEXTURES_PER_TARGET`] textures a target and [`VIEWS_MOST`] views in all. When the target is
//! confirmed and the DUI's picture is in our texture, the view is made on ours: at once, in the
//! hook, when the game makes it after; at the next present, again at the game's handle with the
//! device's own method, when it made it before ([`frame`]). When the claim goes while the target
//! lives, or the target goes, the view is made back on the game's texture and our reference goes.
//! A view the game makes at a candidate's handle of anything else takes the handle back: it is
//! never written again ([`seen`]). Two live targets of one size are never told apart: neither is
//! matched.
//!
//! Our texture per DUI has the DUI's size and is filled at each present when its page drew a new
//! picture. A copy of a view the game made earlier may name our texture for a while after its
//! view is given back, so a texture is not let go with its DUI: it rests, and serves the next DUI
//! of its size ([`Surface::rested`]). Whether the game picks up a view made again at its handle, the colours, and which
//! part of our texture its screen shows, need checking in the game.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::device::Texture;
use super::screen_swap::{self, create_view, texture, view_on_ours};
use super::upload::{Uploads, take};
use crate::pages::dui::Memory;
use crate::platform::model_screen::{self, Target};
use crate::platform::settings;

/// The most views of the game's textures kept as candidates at once.
const VIEWS_MOST: usize = 32;
/// The most textures one target is matched to: a target the game draws in turns has two.
const TEXTURES_PER_TARGET: usize = 2;
/// The presents a texture rests after its last view was given back, before another DUI's picture
/// goes into it or it is let go.
const REST_PRESENTS: u32 = 600;
/// The most textures at rest; past it the one that rested longest is let go.
const RESTING_MOST: usize = 4;
/// The most textures of ours at once, at rest or not; past it a DUI waits for one.
const SURFACES_MOST: usize = 12;

/// A view the game made of a texture that may be a target's.
#[derive(Clone, Copy)]
struct Candidate {
    target: i32,
    /// The game's texture (an `ID3D12Resource`), with a reference of ours.
    resource: usize,
    format: DXGI_FORMAT,
    handle: usize,
    desc: Option<D3D12_SHADER_RESOURCE_VIEW_DESC>,
    /// The DUI whose texture the view is made on now.
    on_ours: Option<u32>,
    /// The game made a view of something else at the handle: it is not ours to write any more.
    taken_back: bool,
}

/// The candidates, and our textures that hold a picture, by DUI.
struct Views {
    candidates: Vec<Candidate>,
    ready: BTreeMap<u32, usize>,
}

// SAFETY: plain numbers and descriptions; the addresses are of free-threaded D3D12 objects.
unsafe impl Send for Views {}

static VIEWS: Mutex<Views> = Mutex::new(Views {
    candidates: Vec::new(),
    ready: BTreeMap::new(),
});

/// Whether any candidate is kept: the view hook's quick answer.
static ANY_CANDIDATE: AtomicBool = AtomicBool::new(false);

/// Our texture for one DUI, and the upload buffers it is filled through.
struct Surface {
    dui: u32,
    texture: Option<Texture>,
    uploads: Uploads,
    /// The memory the texture's picture is from: a DUI made again under its number has other
    /// memory, numbered from the start again. Held weakly, so its address is not another's while
    /// this is kept.
    source: Weak<Memory>,
    /// The presents since a DUI or a view needed it.
    resting: u32,
}

impl Surface {
    /// Whether nothing of the game's can name the texture any more.
    fn rested(&self) -> bool {
        self.resting >= REST_PRESENTS
    }
}

// SAFETY: D3D12 objects are free-threaded; the rest is plain data behind the mutex.
unsafe impl Send for Surface {}

static SURFACES: Mutex<Vec<Surface>> = Mutex::new(Vec::new());

fn views() -> std::sync::MutexGuard<'static, Views> {
    VIEWS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether a present has work here: a DUI is claimed for a model, a view is to be given back, or
/// the trace follows the game's views.
pub(super) fn wanted() -> bool {
    model_screen::any_claim()
        || ANY_CANDIDATE.load(Ordering::Acquire)
        || (model_screen::supported() && settings::screens_trace())
}

/// A frame's list may not have run: what our textures hold is not known.
pub(super) fn missed() {
    let mut surfaces = SURFACES.lock().unwrap_or_else(|e| e.into_inner());
    for texture in surfaces.iter_mut().filter_map(|it| it.texture.as_mut()) {
        texture.forget();
    }
}

/// The game makes a view of `resource` at `handle`: a candidate there of another resource is not
/// ours to write any more.
pub(super) fn seen(resource: *mut c_void, handle: usize) {
    if !ANY_CANDIDATE.load(Ordering::Acquire) {
        return;
    }
    for candidate in &mut views().candidates {
        if candidate.handle == handle && candidate.resource != resource as usize {
            candidate.taken_back = true;
            candidate.on_ours = None;
        }
    }
}

/// Whether a resource of `desc` may be a script render target's texture: 2D, one layer, drawn
/// into.
fn is_target_texture(desc: &D3D12_RESOURCE_DESC) -> bool {
    desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && (desc.Flags.0 & D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET.0) != 0
        && desc.DepthOrArraySize == 1
}

/// The one live target of this size; none when no target or more than one has it.
fn only_one(targets: &[Target], width: u64, height: u32) -> Option<Target> {
    let mut sized = targets
        .iter()
        .filter(|target| u64::from(target.width) == width && target.height == height);
    let first = *sized.next()?;
    sized.next().is_none().then_some(first)
}

/// The model screens' say on a view the game makes ([`screen_swap::Matcher`]).
///
/// # Safety
/// As [`screen_swap::Matcher`].
pub(super) unsafe fn matched(
    resource: *mut c_void,
    desc: *const D3D12_SHADER_RESOURCE_VIEW_DESC,
    handle: usize,
) -> Option<(usize, D3D12_SHADER_RESOURCE_VIEW_DESC)> {
    let trace = settings::screens_trace();
    if !model_screen::any_target() && !trace {
        return None;
    }
    // SAFETY: the caller's resource, borrowed for the call.
    let game = unsafe { ID3D12Resource::from_raw_borrowed(&resource) }?;
    // SAFETY: a live resource's description.
    let made = unsafe { game.GetDesc() };
    if !is_target_texture(&made) {
        return None;
    }
    if trace {
        tracing::info!(
            "model screens: the game views a texture of {} x {}, format {}, flags {:#x}",
            made.Width,
            made.Height,
            made.Format.0,
            made.Flags.0
        );
    }
    let target = only_one(&model_screen::targets(), made.Width, made.Height)
        .filter(|target| target.follow)?;
    // SAFETY: the caller's description, if any.
    let game_view = unsafe { desc.as_ref() }.copied();
    let ours = keep_candidate(game, made.Format, handle, game_view, target)?;
    model_screen::mark_shown(target.id);
    Some((ours, view_on_ours(game_view.as_ref(), made.Format)))
}

/// The view kept as a candidate for `target`; our texture to make it on, when the target shows
/// a DUI whose picture is ready.
fn keep_candidate(
    game: &ID3D12Resource,
    format: DXGI_FORMAT,
    handle: usize,
    desc: Option<D3D12_SHADER_RESOURCE_VIEW_DESC>,
    target: Target,
) -> Option<usize> {
    let raw = game.as_raw() as usize;
    let mut views = views();
    let textures: BTreeSet<usize> = views
        .candidates
        .iter()
        .filter(|candidate| candidate.target == target.id)
        .map(|candidate| candidate.resource)
        .collect();
    if !textures.contains(&raw) && textures.len() >= TEXTURES_PER_TARGET {
        return None;
    }
    let ours = target
        .swap
        .and_then(|dui| Some((dui, *views.ready.get(&dui)?)));
    let on_ours = ours.map(|(dui, _)| dui);
    if let Some(known) = views
        .candidates
        .iter_mut()
        .find(|candidate| candidate.resource == raw && candidate.handle == handle)
    {
        known.target = target.id;
        known.desc = desc;
        known.on_ours = on_ours;
        known.taken_back = false;
    } else if views.candidates.len() < VIEWS_MOST {
        views.candidates.push(Candidate {
            target: target.id,
            // Our reference, let go in `follow`.
            resource: game.clone().into_raw() as usize,
            format,
            handle,
            desc,
            on_ours,
            taken_back: false,
        });
        ANY_CANDIDATE.store(true, Ordering::Release);
    } else {
        return None;
    }
    ours.map(|(_, texture)| texture)
}

/// One present: the claimed DUIs' pictures copied into our textures, the views the game made
/// before made again on ours, the views of a target no DUI is for given back.
///
/// # Safety
/// As `Compose::draw`: an open list on the live `device`.
pub(super) unsafe fn frame(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    keep: &dyn Fn(*mut c_void),
) {
    let claimed: Vec<u32> = model_screen::claims()
        .iter()
        .map(|claim| claim.dui)
        .collect();
    if !wanted()
        && SURFACES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    {
        return;
    }
    // SAFETY: the caller's device.
    if !unsafe { screen_swap::hook(device) } || !screen_swap::is_hooked_device(device) {
        return;
    }
    let targets = model_screen::targets();
    let mut surfaces = SURFACES.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the caller's contract.
    let named = unsafe { give_back(device, &targets, keep) };
    let ready = fill(device, list, &mut surfaces, (&claimed, &named), keep);
    // SAFETY: the caller's contract.
    let shown = unsafe { make_on_ours(device, &targets, ready) };
    model_screen::set_shown(shown);
}

/// The views of targets that went, or that no DUI is for any more, made back on the game's
/// texture; the candidates of targets that went let go (our reference with them). The DUIs whose
/// textures views still name.
///
/// # Safety
/// As [`frame`].
unsafe fn give_back(
    device: &ID3D12Device,
    targets: &[Target],
    keep: &dyn Fn(*mut c_void),
) -> BTreeSet<u32> {
    let mut views = views();
    views.candidates.retain_mut(|candidate| {
        let target = targets
            .iter()
            .find(|target| target.id == candidate.target)
            .filter(|target| target.follow || candidate.on_ours.is_some())
            .filter(|_| !candidate.taken_back);
        let wanted = target.and_then(|target| target.swap);
        if candidate.on_ours.is_some() && wanted != candidate.on_ours {
            // SAFETY: the game's texture (our reference holds it) and its own view, at the handle
            // the game made it at and has made no other view at since.
            if unsafe {
                create_view(
                    device,
                    candidate.resource,
                    candidate.desc.as_ref(),
                    candidate.handle,
                )
            } {
                candidate.on_ours = None;
            }
        }
        if target.is_none() {
            // SAFETY: our own reference, taken in `keep_candidate`; the list that may read the
            // texture keeps one of its own until it has run.
            unsafe {
                keep(candidate.resource as *mut c_void);
                drop(ID3D12Resource::from_raw(candidate.resource as *mut c_void));
            }
            return false;
        }
        true
    });
    ANY_CANDIDATE.store(!views.candidates.is_empty(), Ordering::Release);
    views
        .candidates
        .iter()
        .filter_map(|candidate| candidate.on_ours)
        .collect()
}

/// Our textures for the claimed DUIs made and filled; those of DUIs neither claimed nor named by a
/// view rest. The ones that hold a picture, by DUI.
fn fill(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    surfaces: &mut Vec<Surface>,
    (claimed, named): (&[u32], &BTreeSet<u32>),
    keep: &dyn Fn(*mut c_void),
) -> BTreeMap<u32, usize> {
    for surface in surfaces.iter_mut() {
        let needed = claimed.contains(&surface.dui) || named.contains(&surface.dui);
        surface.resting = if needed {
            0
        } else {
            surface.resting.saturating_add(1)
        };
    }
    let_go(surfaces, keep);
    let mut ready = BTreeMap::new();
    for &dui in claimed {
        let Some((memory, size)) = crate::pages::dui::model_screen::memory(dui) else {
            continue;
        };
        let Some(surface) = surface_for(surfaces, dui, size, device) else {
            continue;
        };
        // SAFETY: as [`frame`].
        if let Err(error) = unsafe { copy(device, list, surface, &memory, size, keep) } {
            tracing::warn!("model screens: a picture was not copied: {error}");
        }
        let filled = surface.texture.as_ref().filter(|it| it.sequence != 0);
        if let Some(texture) = filled {
            ready.insert(dui, texture.resource.as_raw() as usize);
        }
    }
    ready
}

/// The textures that rested longest let go, past [`RESTING_MOST`] at rest.
fn let_go(surfaces: &mut Vec<Surface>, keep: &dyn Fn(*mut c_void)) {
    while surfaces.iter().filter(|surface| surface.rested()).count() > RESTING_MOST {
        let longest = (0..surfaces.len()).max_by_key(|&at| surfaces[at].resting);
        let Some(texture) = longest.and_then(|at| surfaces.remove(at).texture) else {
            continue;
        };
        keep(texture.resource.as_raw());
    }
}

/// DUI `dui`'s surface, of its `size`: the one it has, a rested one of that size, or a new one.
fn surface_for<'a>(
    surfaces: &'a mut Vec<Surface>,
    dui: u32,
    size: (u32, u32),
    device: &ID3D12Device,
) -> Option<&'a mut Surface> {
    let sized = |surface: &Surface| {
        surface
            .texture
            .as_ref()
            .is_some_and(|texture| (texture.width, texture.height) == size)
    };
    if let Some(at) = surfaces.iter().position(|it| it.dui == dui && sized(it)) {
        return surfaces.get_mut(at);
    }
    if let Some(at) = surfaces.iter().position(|it| it.rested() && sized(it)) {
        let surface = &mut surfaces[at];
        (surface.dui, surface.resting) = (dui, 0);
        surface.texture.iter_mut().for_each(Texture::forget);
        return Some(surface);
    }
    if surfaces.len() >= SURFACES_MOST {
        return None;
    }
    let made = texture(device, size)
        .inspect_err(|error| tracing::warn!("model screens: no texture for a screen: {error}"))
        .ok()?;
    surfaces.push(Surface {
        dui,
        texture: Some(made),
        uploads: Uploads::default(),
        source: Weak::new(),
        resting: 0,
    });
    surfaces.last_mut()
}

/// The DUI's newest picture into the surface's texture, when it is new: only what changed since the
/// one it holds, when that is of the same memory.
///
/// # Safety
/// As [`frame`].
unsafe fn copy(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    surface: &mut Surface,
    memory: &Arc<Memory>,
    size: (u32, u32),
    keep: &dyn Fn(*mut c_void),
) -> windows::core::Result<()> {
    let same = std::ptr::eq(surface.source.as_ptr(), Arc::as_ptr(memory));
    if !same {
        // Another memory's picture: none of this one's until it is copied.
        surface.texture.iter_mut().for_each(Texture::forget);
    }
    let Some(peek) = memory.0.peek() else {
        return Ok(());
    };
    let new = surface
        .texture
        .as_ref()
        .is_some_and(|texture| texture.sequence != peek.sequence);
    if !new || (peek.width, peek.height) != size {
        return Ok(());
    }
    // SAFETY: the caller's contract; our texture has the picture's size, so it stays ours.
    let taken = unsafe {
        take(
            device,
            list,
            &mut surface.texture,
            &mut surface.uploads,
            &memory.0,
            (peek, same),
            keep,
        )
    }?;
    // Not when the host wrote meanwhile: the next frame tries again.
    if taken {
        surface.source = Arc::downgrade(memory);
    }
    Ok(())
}

/// The views of confirmed targets made again on our textures where they are not yet; the
/// targets that show their DUI now.
///
/// # Safety
/// As [`frame`].
unsafe fn make_on_ours(
    device: &ID3D12Device,
    targets: &[Target],
    ready: BTreeMap<u32, usize>,
) -> BTreeSet<i32> {
    let mut views = views();
    views.ready = ready;
    let mut shown = BTreeSet::new();
    let Views { candidates, ready } = &mut *views;
    for candidate in candidates.iter_mut() {
        let Some(dui) = targets
            .iter()
            .find(|target| target.id == candidate.target)
            .and_then(|target| target.swap)
        else {
            continue;
        };
        let Some(&ours) = ready.get(&dui) else {
            continue;
        };
        if candidate.taken_back {
            continue;
        }
        if candidate.on_ours != Some(dui) {
            let view = view_on_ours(candidate.desc.as_ref(), candidate.format);
            // SAFETY: our live texture (let go only once no view names it) and a view of it,
            // at the handle the game made its own at.
            if !unsafe { create_view(device, ours, Some(&view), candidate.handle) } {
                continue;
            }
            candidate.on_ours = Some(dui);
        }
        shown.insert(candidate.target);
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(id: i32, width: u32, height: u32) -> Target {
        Target {
            id,
            width,
            height,
            swap: None,
            follow: true,
        }
    }

    #[test]
    fn a_texture_is_matched_only_to_the_one_target_of_its_size() {
        let targets = [
            target(1, 1024, 1024),
            target(2, 512, 256),
            target(3, 512, 256),
        ];
        assert_eq!(only_one(&targets, 1024, 1024), Some(targets[0]));
        assert_eq!(only_one(&targets, 512, 256), None);
        assert_eq!(only_one(&targets, 64, 64), None);
    }

    #[test]
    fn only_a_two_dimensional_texture_drawn_into_may_be_a_target_s() {
        let mut desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 1024,
            Height: 1024,
            DepthOrArraySize: 1,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        };
        assert!(is_target_texture(&desc));
        desc.DepthOrArraySize = 6;
        assert!(!is_target_texture(&desc));
        desc.DepthOrArraySize = 1;
        desc.Flags = D3D12_RESOURCE_FLAG_NONE;
        assert!(!is_target_texture(&desc));
    }
}
