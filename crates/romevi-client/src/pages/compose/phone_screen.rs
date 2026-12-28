// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's page on the game phone's own screen (`dui:SetOnPhone`).
//!
//! The game draws the phone's screen into a render target of its own, twice as tall as it is
//! wide, made again each time the phone comes out, and the phone's model samples it through a
//! shader resource view. While a DUI is on the phone, the views the game makes of such a target
//! ([`is_screen`]) are made on a texture of ours instead ([`on_view`], in the device's
//! `CreateShaderResourceView`), and the DUI's picture is copied into that texture at each
//! present when it changed.
//!
//! The phone may be in the player's hand already: an app of a resource's opens there and closes
//! again. So the views the game made at the pull-out are kept ([`Kept`]) while a page may come
//! ([`wanted`]), with a reference to its texture, and are made again at the game's own handle, on
//! our texture or back on the game's ([`turn`]), as the game models' screens do
//! (`super::model_screen`). They are let go when the phone is put away.
//!
//! The device's method is hooked the first time a DUI goes on the phone, or a server has an app that
//! shows a page; our texture is never let go (a view the game keeps may name it). Which targets are
//! the phone's screen, that the game samples the view it makes at the pull-out, and that it picks
//! up one made again at its handle, need checking in the game.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use romevi_session::nui::dui::PHONE_SCREEN;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::device::Texture;
use super::screen_swap::{self, RETIRED, create_view, texture, view_on_ours};
use super::upload::{Fill, Uploads, upload};
use crate::pages::dui::Memory;
use crate::platform::{phone_apps, phone_screen as state};

/// The narrowest and widest render target taken for the phone's screen, in pixels.
const SCREEN_WIDTHS: (u64, u64) = (256, 1024);
/// The phone's screen is this many times as tall as it is wide.
const SCREEN_TALL: u64 = 2;

/// Our texture (its `ID3D12Resource`), 0 before it is made.
static OURS: AtomicUsize = AtomicUsize::new(0);
/// Whether the game's views of its phone screen are made on ours now.
static SHOWING: AtomicBool = AtomicBool::new(false);

/// Our texture and the upload buffers it is filled through, for the device they are made on.
struct Screen {
    device: usize,
    texture: Option<Texture>,
    uploads: Uploads,
    /// The memory the texture's picture is from: another page's is another picture.
    source: usize,
}

/// The most views of the phone's screen kept at once: a phone has one, and another may come before
/// the last is let go.
const KEPT_MOST: usize = 4;

/// A view the game made of its phone's screen.
struct Kept {
    /// The game's texture (an `ID3D12Resource`), with a reference of ours.
    resource: usize,
    format: DXGI_FORMAT,
    handle: usize,
    desc: Option<D3D12_SHADER_RESOURCE_VIEW_DESC>,
    /// The view is made on our texture now.
    on_ours: bool,
    /// The game made a view of something else at the handle: it is not ours to write any more.
    taken_back: bool,
}

/// The views kept, and whether the phone was in the hand since the first of them.
struct Views {
    kept: Vec<Kept>,
    was_out: bool,
}

// SAFETY: plain numbers and descriptions; the addresses are of free-threaded D3D12 objects.
unsafe impl Send for Views {}

static KEPT: Mutex<Views> = Mutex::new(Views {
    kept: Vec::new(),
    was_out: false,
});
/// Whether any view is kept: the view hook's quick answer.
static ANY_KEPT: AtomicBool = AtomicBool::new(false);

fn views() -> std::sync::MutexGuard<'static, Views> {
    KEPT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether a present has work here: a page is on the phone, a view of its screen is to be looked
/// after, or the hook is still to go in for the pages that may come.
pub(super) fn wanted() -> bool {
    (phone_apps::any() && !screen_swap::tried())
        || ANY_KEPT.load(Ordering::Acquire)
        || SHOWING.load(Ordering::Acquire)
        || crate::pages::dui::on_phone().is_some()
}

/// The game makes a view of `resource` at `handle`: one kept there of another resource is not ours
/// to write any more.
pub(super) fn seen(resource: *mut c_void, handle: usize) {
    if !ANY_KEPT.load(Ordering::Acquire) {
        return;
    }
    for view in &mut views().kept {
        if view.handle == handle && view.resource != resource as usize {
            view.taken_back = true;
            view.on_ours = false;
        }
    }
}

// SAFETY: D3D12 objects are free-threaded; the rest is plain data behind the mutex.
unsafe impl Send for Screen {}

static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);
/// Whether a resource of `desc` is the phone's screen: a 2D render target of red, green, blue
/// and alpha bytes, [`SCREEN_TALL`] times as tall as wide.
pub(super) fn is_screen(desc: &D3D12_RESOURCE_DESC) -> bool {
    let rgba = [
        DXGI_FORMAT_R8G8B8A8_TYPELESS,
        DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
    ];
    desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && (desc.Flags.0 & D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET.0) != 0
        && desc.DepthOrArraySize == 1
        && (SCREEN_WIDTHS.0..=SCREEN_WIDTHS.1).contains(&desc.Width)
        && u64::from(desc.Height) == desc.Width * SCREEN_TALL
        && rgba.contains(&desc.Format)
}

/// The view the game makes of its phone's screen, kept for a page that comes or goes later.
fn keep_view(
    game: &ID3D12Resource,
    format: DXGI_FORMAT,
    handle: usize,
    desc: Option<D3D12_SHADER_RESOURCE_VIEW_DESC>,
    on_ours: bool,
) {
    let raw = game.as_raw() as usize;
    let mut views = views();
    if let Some(known) = views
        .kept
        .iter_mut()
        .find(|view| view.resource == raw && view.handle == handle)
    {
        known.desc = desc;
        known.on_ours = on_ours;
        known.taken_back = false;
    } else if views.kept.len() < KEPT_MOST {
        views.kept.push(Kept {
            // Our reference, let go in `turn`.
            resource: game.clone().into_raw() as usize,
            format,
            handle,
            desc,
            on_ours,
            taken_back: false,
        });
        ANY_KEPT.store(true, Ordering::Release);
    }
}

/// The phone's say on a view the game makes ([`screen_swap::Matcher`]): a view of its screen is
/// kept, and made on our texture while a page is on the phone.
///
/// # Safety
/// As [`screen_swap::Matcher`].
pub(super) unsafe fn matched(
    resource: *mut c_void,
    desc: *const D3D12_SHADER_RESOURCE_VIEW_DESC,
    handle: usize,
) -> Option<(usize, D3D12_SHADER_RESOURCE_VIEW_DESC)> {
    let ours = OURS.load(Ordering::Acquire);
    let showing = SHOWING.load(Ordering::Acquire) && ours != 0;
    if (!showing && !phone_apps::any()) || resource as usize == ours {
        return None;
    }
    // SAFETY: the caller's resource, borrowed for the call.
    let game = unsafe { ID3D12Resource::from_raw_borrowed(&resource) }?;
    // SAFETY: a live resource's description.
    let made = unsafe { game.GetDesc() };
    if !is_screen(&made) {
        return None;
    }
    // SAFETY: the caller's description, if any.
    let game_view = unsafe { desc.as_ref() }.copied();
    keep_view(game, made.Format, handle, game_view, showing);
    showing.then(|| (ours, view_on_ours(game_view.as_ref(), made.Format)))
}

/// No page on the phone this frame: the views the game makes are its own again.
pub(super) fn off() {
    SHOWING.store(false, Ordering::Release);
    state::set(false);
}

/// One present: the page on the phone (`memory`; none: [`off`]) copied into our texture when its
/// host drew a new picture, and the game's views on it once it holds one.
///
/// # Safety
/// As `Compose::draw`: an open list on the live `device`.
pub(super) unsafe fn frame(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    memory: Option<&Memory>,
    keep: &dyn Fn(*mut c_void),
) {
    // SAFETY: the caller's device.
    let hooked = wanted() && unsafe { screen_swap::hook(device) };
    if !hooked {
        off();
        return;
    }
    // SAFETY: the caller's contract.
    let ours = memory.and_then(|memory| unsafe { filled(device, list, memory, keep) });
    if let Some(ours) = ours {
        OURS.store(ours, Ordering::Release);
        SHOWING.store(true, Ordering::Release);
        state::set(true);
    } else {
        off();
    }
    // SAFETY: the caller's contract.
    unsafe { turn(device, ours, keep) };
}

/// Our texture with the newest picture of `memory` in it, once it holds one of that page.
///
/// # Safety
/// As [`frame`].
unsafe fn filled(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    memory: &Memory,
    keep: &dyn Fn(*mut c_void),
) -> Option<usize> {
    let mut slot = SCREEN.lock().unwrap_or_else(|e| e.into_inner());
    let screen = made_for(&mut slot, device)?;
    let source = std::ptr::from_ref(memory) as usize;
    if std::mem::replace(&mut screen.source, source) != source
        && let Some(texture) = &mut screen.texture
    {
        texture.forget();
    }
    // SAFETY: the caller's contract.
    if let Err(error) = unsafe { copy(device, list, screen, memory, keep) } {
        tracing::warn!("phone screen: a picture was not copied: {error}");
    }
    let texture = screen.texture.as_ref()?;
    (texture.sequence != 0).then(|| texture.resource.as_raw() as usize)
}

/// The views the game made before, made again: on our texture (`ours`) while it shows a page, else
/// back on the game's. Those of a phone that was put away, or whose handle the game uses for
/// something else, are let go.
///
/// # Safety
/// As [`frame`].
unsafe fn turn(device: &ID3D12Device, ours: Option<usize>, keep: &dyn Fn(*mut c_void)) {
    let mut views = views();
    let out = state::out();
    let put_away = std::mem::replace(&mut views.was_out, out) && !out;
    if !screen_swap::is_hooked_device(device) {
        state::set_seen(false);
        return;
    }
    views.kept.retain_mut(|view| {
        if !view.taken_back && view.on_ours != (ours.is_some() && !put_away) {
            let made = if view.on_ours {
                // SAFETY: the game's texture (our reference holds it) and its own view, at the
                // handle the game made it at and has made no other view at since.
                unsafe { create_view(device, view.resource, view.desc.as_ref(), view.handle) }
            } else if let Some(ours) = ours {
                let desc = view_on_ours(view.desc.as_ref(), view.format);
                // SAFETY: our texture, never let go, and a view of it, at the same handle.
                unsafe { create_view(device, ours, Some(&desc), view.handle) }
            } else {
                false
            };
            if made {
                view.on_ours = !view.on_ours;
            }
        }
        if view.taken_back || put_away {
            // SAFETY: our own reference, taken in `keep_view`; the list that may read the texture
            // keeps one of its own until it has run.
            unsafe {
                keep(view.resource as *mut c_void);
                drop(ID3D12Resource::from_raw(view.resource as *mut c_void));
            }
            return false;
        }
        true
    });
    ANY_KEPT.store(!views.kept.is_empty(), Ordering::Release);
    state::set_seen(ours.is_some() && views.kept.iter().any(|view| view.on_ours));
}

/// The DUI's newest picture into our texture, when it is new and of the phone's size.
///
/// # Safety
/// As [`frame`].
unsafe fn copy(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    screen: &mut Screen,
    memory: &Memory,
    keep: &dyn Fn(*mut c_void),
) -> windows::core::Result<()> {
    let Some(peek) = memory.0.peek() else {
        return Ok(());
    };
    let new = screen
        .texture
        .as_ref()
        .is_some_and(|texture| texture.sequence != peek.sequence);
    if !new || (peek.width, peek.height) != PHONE_SCREEN {
        return Ok(());
    }
    // SAFETY: the caller's contract; our texture has the picture's size, so it stays ours.
    unsafe {
        upload(
            device,
            list,
            &mut screen.texture,
            &mut screen.uploads,
            &mut |rows, pitch| memory.0.read_rows(peek, rows, pitch).is_some(),
            Fill::of(&peek),
            keep,
        )
    }
}

/// Our screen for `device`, made the first time (a texture of another device is retired).
fn made_for<'a>(slot: &'a mut Option<Screen>, device: &ID3D12Device) -> Option<&'a mut Screen> {
    let raw = device.as_raw() as usize;
    if let Some(old) = slot.take_if(|screen| screen.device != raw) {
        let mut retired = RETIRED.lock().unwrap_or_else(|e| e.into_inner());
        retired.extend(
            old.texture
                .map(|texture| texture.resource.into_raw() as usize),
        );
    }
    if slot.is_none() {
        match texture(device, PHONE_SCREEN) {
            Ok(texture) => {
                *slot = Some(Screen {
                    device: raw,
                    texture: Some(texture),
                    uploads: Uploads::default(),
                    source: 0,
                });
            }
            Err(error) => tracing::warn!("phone screen: no texture for the screen: {error}"),
        }
    }
    slot.as_mut()
}
