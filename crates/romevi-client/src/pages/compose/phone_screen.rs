// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's page on the game phone's own screen (`dui:SetOnPhone`).
//!
//! The game draws the phone's screen into a render target of its own, twice as tall as it is
//! wide, made again each time the phone comes out, and the phone's model samples it through a
//! shader resource view. The game copies that view once, as it makes it: one made again later at the
//! same place is never seen. An app of a resource's opens and closes while the phone is in the hand,
//! so the view the game makes ([`is_screen`]) is made on a texture of ours from the start
//! ([`matched`], in the device's `CreateShaderResourceView`), while a page may come. Into that one
//! goes what the game draws on its own target, as it is done with it ([`super::phone_copy`]), or at
//! each present the page on the phone ([`frame`]). Where a page or a server with such apps comes while the phone is out already, the
//! page shows from the next time it comes out.
//!
//! The device's method is hooked the first time a DUI goes on the phone, or a server has an app that
//! shows a page; the texture the views name is never let go (a view the game keeps may name it).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

use romevi_session::nui::dui::PHONE_SCREEN;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::blit::{Views, picture_view, scissor, viewport};
use super::device::{COMPOSE, Texture, transition};
use super::draw::made_for as drawing;
use super::screen_swap::{self, RETIRED, screen_texture, texture};
use super::upload::{Uploads, take};
use super::{depth, phone_copy};
use crate::pages::dui::Memory;
use crate::pages::notice::Panel;
use crate::platform::{phone_apps, phone_screen as state};

/// The narrowest and widest render target taken for the phone's screen, in pixels.
const SCREEN_WIDTHS: (u64, u64) = (256, 1024);
/// The phone's screen is this many times as tall as it is wide.
const SCREEN_TALL: u64 = 2;

/// The texture the views of the phone's screen are made on (its `ID3D12Resource`), 0 before it is
/// made.
static OURS: AtomicUsize = AtomicUsize::new(0);
/// Whether a page is on the phone.
static SHOWING: AtomicBool = AtomicBool::new(false);

/// Our textures and the upload buffers the page's is filled through, for the device they are made
/// on.
struct Screen {
    device: usize,
    /// The page's picture.
    texture: Option<Texture>,
    uploads: Uploads,
    /// The memory the texture's picture is from: another page's is another picture, numbered from
    /// the start again. Held weakly, so its address is not another's while this is kept.
    source: Weak<Memory>,
    /// What the phone shows ([`OURS`]).
    shown: ID3D12Resource,
    /// The game's own screen as it was last drawn, for when a page goes.
    games: ID3D12Resource,
}

/// Whether a present has work here: a page is on the phone or may come, or its screen goes through
/// our texture.
pub(super) fn wanted() -> bool {
    (phone_apps::any() && (!screen_swap::tried() || OURS.load(Ordering::Acquire) == 0))
        || phone_copy::any_kept()
        || SHOWING.load(Ordering::Acquire)
        || crate::pages::dui::on_phone().is_some()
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

/// The phone's say on a view the game makes ([`screen_swap::Matcher`]): a view of its screen is
/// made on our texture while a page is on the phone or may come.
///
/// # Safety
/// As [`screen_swap::Matcher`].
pub(super) unsafe fn matched(
    resource: *mut c_void,
    desc: *const D3D12_SHADER_RESOURCE_VIEW_DESC,
    _handle: usize,
) -> Option<(usize, D3D12_SHADER_RESOURCE_VIEW_DESC)> {
    let ours = OURS.load(Ordering::Acquire);
    let follows = SHOWING.load(Ordering::Acquire) || phone_apps::any();
    if ours == 0 || !follows || depth::refused() {
        return None;
    }
    // SAFETY: the caller's resource, borrowed for the call.
    let game = unsafe { ID3D12Resource::from_raw_borrowed(&resource) }?;
    // SAFETY: a live resource's description.
    let made = unsafe { game.GetDesc() };
    if !is_screen(&made) || (made.Width, made.Height) != size_of_ours() {
        return None;
    }
    if phone_copy::is_ours(resource as usize) {
        return None;
    }
    phone_copy::keep_target(game, &made);
    // SAFETY: the caller's description, if any. Ours has the game's size and family of formats.
    let view = unsafe { desc.as_ref() }.copied();
    let whole = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: made.Format,
        ..picture_view()
    };
    Some((ours, view.unwrap_or(whole)))
}

/// No page on the phone this frame.
pub(super) fn off() {
    SHOWING.store(false, Ordering::Release);
    state::set(false);
    state::set_seen(false);
}

fn size_of_ours() -> (u64, u32) {
    (u64::from(PHONE_SCREEN.0), PHONE_SCREEN.1)
}

/// One present: the page on the phone (`memory`) drawn into the texture the phone shows; once it is
/// gone, the game's own screen again.
///
/// # Safety
/// As `Compose::draw`: an open list on the live `device`.
pub(super) unsafe fn frame(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    memory: Option<&Arc<Memory>>,
    keep: &dyn Fn(*mut c_void),
) {
    // SAFETY: the caller's device.
    let hooked = wanted() && unsafe { screen_swap::hook(device) };
    if !hooked || !screen_swap::is_hooked_device(device) {
        off();
        return;
    }
    // SAFETY: the caller's device, the one the game's lists are of.
    unsafe { depth::install(device) };
    let mut slot = SCREEN.lock().unwrap_or_else(|e| e.into_inner());
    let Some(screen) = made_for(&mut slot, device) else {
        off();
        return;
    };
    // SAFETY: the caller's contract.
    let page = memory.and_then(|memory| unsafe { filled(device, list, screen, memory, keep) });
    let out = phone_copy::is_out();
    let had = SHOWING.swap(page.is_some(), Ordering::AcqRel);
    phone_copy::page_shows(page.is_some());
    state::set(page.is_some());
    state::set_seen(page.is_some() && out);
    // SAFETY: the caller's contract; our textures rest in the pixel-shader-resource state.
    unsafe {
        match page {
            Some(page) if out => show(device, list, &screen.shown, &page, keep),
            None if had => phone_copy::copy(list, &screen.games, &screen.shown),
            _ => {}
        }
    }
}

/// `page` drawn over all of `shown`, its bytes as they are.
///
/// # Safety
/// As [`frame`]; both are ours, in the pixel-shader-resource state.
unsafe fn show(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    shown: &ID3D12Resource,
    page: &ID3D12Resource,
    keep: &dyn Fn(*mut c_void),
) {
    let mut all = COMPOSE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(compose) = drawing(&mut all, device) else {
        return;
    };
    let whole = Panel {
        x: 0,
        y: 0,
        width: PHONE_SCREEN.0,
        height: PHONE_SCREEN.1,
    };
    let (readable, drawn_on) = (
        D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        D3D12_RESOURCE_STATE_RENDER_TARGET,
    );
    let written = DXGI_FORMAT_R8G8B8A8_UNORM;
    let views = Views {
        source: picture_view(),
        target: Some(D3D12_RENDER_TARGET_VIEW_DESC {
            Format: written,
            ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D,
            ..Default::default()
        }),
        format: written,
        clears: true,
    };
    let through = (viewport(whole), scissor(whole));
    // SAFETY: the caller's contract: our texture is taken to the state it is drawn on in and back.
    unsafe {
        list.ResourceBarrier(&[transition(shown, readable, drawn_on)]);
        compose.record(
            device,
            list,
            shown,
            Some(page),
            (&views, [0, 0]),
            through,
            keep,
        );
        list.ResourceBarrier(&[transition(shown, drawn_on, readable)]);
    }
}

/// The page's texture with the newest picture of `memory` in it, once it holds one of that page.
///
/// # Safety
/// As [`frame`].
unsafe fn filled(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    screen: &mut Screen,
    memory: &Arc<Memory>,
    keep: &dyn Fn(*mut c_void),
) -> Option<ID3D12Resource> {
    // SAFETY: the caller's contract.
    if let Err(error) = unsafe { copy(device, list, screen, memory, keep) } {
        tracing::warn!("phone screen: a picture was not copied: {error}");
    }
    let texture = screen.texture.as_ref()?;
    (texture.sequence != 0).then(|| texture.resource.clone())
}

/// The DUI's newest picture into our texture, when it is new and of the phone's size: only what
/// changed since the one it holds, when that is of the same memory.
///
/// # Safety
/// As [`frame`].
unsafe fn copy(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    screen: &mut Screen,
    memory: &Arc<Memory>,
    keep: &dyn Fn(*mut c_void),
) -> windows::core::Result<()> {
    let same = std::ptr::eq(screen.source.as_ptr(), Arc::as_ptr(memory));
    if !same && let Some(texture) = &mut screen.texture {
        // Another page's picture: none of this one's until it is copied.
        texture.forget();
    }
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
    let taken = unsafe {
        take(
            device,
            list,
            &mut screen.texture,
            &mut screen.uploads,
            &memory.0,
            (peek, same),
            keep,
        )
    }?;
    // Not when the host wrote meanwhile: the next frame tries again.
    if taken {
        screen.source = Arc::downgrade(memory);
    }
    Ok(())
}

/// Our screen for `device`, made the first time (the textures of another device are retired).
fn made_for<'a>(slot: &'a mut Option<Screen>, device: &ID3D12Device) -> Option<&'a mut Screen> {
    let raw = device.as_raw() as usize;
    if let Some(old) = slot.take_if(|screen| screen.device != raw) {
        let mut retired = RETIRED.lock().unwrap_or_else(|e| e.into_inner());
        let page = old.texture.map(|texture| texture.resource);
        retired.extend(
            page.into_iter()
                .chain([old.shown, old.games])
                .map(|texture| texture.into_raw() as usize),
        );
    }
    if slot.is_none() {
        let made = || {
            let page = texture(device, PHONE_SCREEN)?;
            let shown = screen_texture(device, PHONE_SCREEN)?;
            Ok((page, shown, screen_texture(device, PHONE_SCREEN)?))
        };
        let made: windows::core::Result<_> = made();
        match made {
            Ok((page, shown, games)) => {
                OURS.store(shown.as_raw() as usize, Ordering::Release);
                phone_copy::into(&shown, &games);
                *slot = Some(Screen {
                    device: raw,
                    texture: Some(page),
                    uploads: Uploads::default(),
                    source: Weak::new(),
                    shown,
                    games,
                });
            }
            Err(error) => tracing::warn!("phone screen: no texture for the screen: {error}"),
        }
    }
    slot.as_mut()
}

#[cfg(test)]
#[path = "phone_screen_tests.rs"]
mod tests;
