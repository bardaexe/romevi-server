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
//! lives, the view is made back on the game's texture; when the game lets the target go, our
//! reference goes, as it does once a target is nobody's. Two live targets of one size are never told apart: neither is matched.
//!
//! Our texture per DUI has the DUI's size and is filled at each present when its page drew a new
//! picture. Whether the game picks up a view made again at its handle, the colours, and which
//! part of our texture its screen shows, need checking in the game.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::device::Texture;
use super::screen_swap::{self, RETIRED, create_view, texture, view_on_ours};
use super::upload::{Uploads, upload};
use crate::platform::model_screen::{self, Target};
use crate::platform::settings;

/// The most views of the game's textures kept as candidates at once.
const VIEWS_MOST: usize = 32;
/// The most textures one target is matched to: a target the game draws in turns has two.
const TEXTURES_PER_TARGET: usize = 2;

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

/// Our texture for one DUI, and the upload buffers it is filled through.
struct Surface {
    dui: u32,
    device: usize,
    texture: Option<Texture>,
    uploads: Uploads,
}

// SAFETY: D3D12 objects are free-threaded; the rest is plain data behind the mutex.
unsafe impl Send for Surface {}

static SURFACES: Mutex<Vec<Surface>> = Mutex::new(Vec::new());

fn views() -> std::sync::MutexGuard<'static, Views> {
    VIEWS.lock().unwrap_or_else(|e| e.into_inner())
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
        known.desc = desc;
        known.on_ours = on_ours;
    } else if views.candidates.len() < VIEWS_MOST {
        views.candidates.push(Candidate {
            target: target.id,
            // Our reference, let go in `follow`.
            resource: game.clone().into_raw() as usize,
            format,
            handle,
            desc,
            on_ours,
        });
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
    let trace = settings::screens_trace();
    let kept = !views().candidates.is_empty();
    if claimed.is_empty() && !trace && !kept {
        return;
    }
    // SAFETY: the caller's device.
    if !unsafe { screen_swap::hook(device) } {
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

/// The views of targets that went let go (our reference with them), the views of targets no DUI
/// is for any more made back on the game's texture. The DUIs whose textures views still name.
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
            .filter(|target| target.follow || candidate.on_ours.is_some());
        let Some(target) = target else {
            // SAFETY: our own reference, taken in `keep_candidate`; the list that may read the
            // texture keeps one of its own until it has run.
            unsafe {
                keep(candidate.resource as *mut c_void);
                drop(ID3D12Resource::from_raw(candidate.resource as *mut c_void));
            }
            return false;
        };
        if candidate.on_ours.is_some() && target.swap != candidate.on_ours {
            // SAFETY: the game's live texture (our reference holds it) and its own view, at the
            // handle the game made it at.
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
        true
    });
    views
        .candidates
        .iter()
        .filter_map(|candidate| candidate.on_ours)
        .collect()
}

/// Our textures for the claimed DUIs made and filled; the textures of DUIs neither claimed nor
/// named by a view let go. Those holding a picture, by DUI.
fn fill(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    surfaces: &mut Vec<Surface>,
    (claimed, named): (&[u32], &BTreeSet<u32>),
    keep: &dyn Fn(*mut c_void),
) -> BTreeMap<u32, usize> {
    let raw = device.as_raw() as usize;
    surfaces.retain_mut(|surface| {
        if surface.device != raw {
            let mut retired = RETIRED.lock().unwrap_or_else(|e| e.into_inner());
            retired.extend(
                surface
                    .texture
                    .take()
                    .map(|texture| texture.resource.into_raw() as usize),
            );
            return false;
        }
        let wanted = claimed.contains(&surface.dui) || named.contains(&surface.dui);
        if !wanted && let Some(texture) = &surface.texture {
            keep(texture.resource.as_raw());
        }
        wanted
    });
    let mut ready = BTreeMap::new();
    for &dui in claimed {
        let Some((memory, size)) = crate::pages::dui::model_screen::memory(dui) else {
            continue;
        };
        let at = match surfaces.iter().position(|surface| surface.dui == dui) {
            Some(at) => at,
            None => {
                surfaces.push(Surface {
                    dui,
                    device: raw,
                    texture: None,
                    uploads: Uploads::default(),
                });
                surfaces.len() - 1
            }
        };
        let surface = &mut surfaces[at];
        // SAFETY: as [`frame`].
        if let Err(error) = unsafe { copy(device, list, surface, &memory, size, keep) } {
            tracing::warn!("model screens: a picture was not copied: {error}");
        }
        if let Some(texture) = surface
            .texture
            .as_ref()
            .filter(|texture| texture.sequence != 0)
        {
            ready.insert(dui, texture.resource.as_raw() as usize);
        }
    }
    ready
}

/// The DUI's newest picture into the surface's texture (made at the DUI's size first), when it
/// is new.
///
/// # Safety
/// As [`frame`].
unsafe fn copy(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    surface: &mut Surface,
    memory: &crate::pages::dui::Memory,
    size: (u32, u32),
    keep: &dyn Fn(*mut c_void),
) -> windows::core::Result<()> {
    let made = surface
        .texture
        .as_ref()
        .is_some_and(|texture| (texture.width, texture.height) == size);
    if !made {
        if let Some(old) = surface.texture.take() {
            keep(old.resource.as_raw());
        }
        surface.texture = Some(texture(device, size)?);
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
    unsafe {
        upload(
            device,
            list,
            &mut surface.texture,
            &mut surface.uploads,
            &mut |rows, pitch| memory.0.read_rows(peek, rows, pitch).is_some(),
            (peek.width, peek.height, peek.sequence),
            keep,
        )
    }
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
