// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Each frame: the pages' picture, the notice and the voice's sign drawn into the game's, and the
//! player's own overlay over them all.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::device::{BROKEN, COMPOSE, Compose, Texture, VIEWS};
use super::quads::Quads;
use super::tally::{self, Seen, What};
use super::upload::{Fill, copy_rows, take, upload};
use super::{Present, VERSION};
use crate::pages::notice::Place;

/// When the pages were last drawn (a frame count, 0: never): input goes to the pages only while
/// they are being drawn.
static DRAWN: AtomicU64 = AtomicU64::new(0);

static FRAMES: AtomicU64 = AtomicU64::new(0);

/// The frames that count as lately for [`drawn_lately`].
const LATELY: u64 = 4;

/// The pages are drawn as one triangle that covers the frame.
const TRIANGLE_VERTICES: u32 = 3;

/// How many frames were presented, for tests.
#[cfg(test)]
pub(super) fn frames() -> u64 {
    FRAMES.load(Ordering::Acquire)
}

/// Whether the pages were drawn in one of the last few frames.
pub fn drawn_lately() -> bool {
    let drawn = DRAWN.load(Ordering::Acquire);
    drawn != 0 && FRAMES.load(Ordering::Acquire).saturating_sub(drawn) <= LATELY
}

/// Whether a frame of this size would draw anything, or a photo or a recording of the game waits for it.
/// As a mod the framework records nothing at all without it, and calls [`skip`].
pub fn wanted(width: u32, height: u32) -> bool {
    if !crate::platform::settings::drawing_layer() || BROKEN.load(Ordering::Acquire) {
        return false;
    }
    if waited_for(Instant::now())
        || super::model_screen::wanted()
        || crate::pages::social::shown().is_some()
        || crate::pages::social::opening(Instant::now()).is_some()
    {
        return true;
    }
    shown(width, height).is_some_and(|shown| {
        let page = shown.picture.is_some_and(|picture| {
            crate::pages::host::focused() || picture.peek().is_none_or(|peek| peek.visible)
        });
        page || shown.notice.is_some()
            || !shown.duis.is_empty()
            || shown.badge.is_some()
            || shown.phone.is_some()
    })
}

/// Whether a photo or a recording of the game waits for the present at `now`, whatever is drawn over it.
fn waited_for(now: Instant) -> bool {
    super::photo::wanted() || crate::pages::screen_grab::needs_a_present(now)
}

/// A frame presented without [`present`]: counted as `present` counts it.
pub fn skip() {
    if next_frame().is_some() {
        super::phone_screen::off();
    }
}

/// A frame something was to be drawn on, presented without it: counted as `present` counts it.
pub fn missed() {
    let overlay = || {
        crate::pages::social::shown().is_some()
            || crate::pages::social::opening(Instant::now()).is_some()
    };
    if next_frame().is_some() && overlay() {
        tally::wanted(What::Overlay);
    }
    // Its list may not have run: what the textures hold is not known.
    for compose in COMPOSE.lock().unwrap_or_else(|e| e.into_inner()).iter_mut() {
        compose.texture.iter_mut().for_each(Texture::forget);
        compose.overlay.forget();
    }
    super::model_screen::missed();
}

/// The count of the frame presented now; none in a safe start (the drawing layer is off):
/// nothing of the framework's is presented then, and no frame is counted.
fn next_frame() -> Option<u64> {
    if !crate::platform::settings::drawing_layer() {
        return None;
    }
    crate::pages::stats::presented();
    tally::next(Instant::now());
    // The hosts begin their next pictures with it.
    crate::pages::host::presented();
    crate::pages::social::presented();
    Some(FRAMES.fetch_add(1, Ordering::AcqRel) + 1)
}

/// One frame: draw the pages over `present`'s back buffer, if there is anything to show.
/// True when something was drawn.
///
/// # Safety
/// `present` is valid for the call, as `romevi_present_v1` says.
pub unsafe fn present(present: *const Present) -> bool {
    let Some(frame) = next_frame() else {
        return false;
    };
    if present.is_null() || BROKEN.load(Ordering::Acquire) {
        return false;
    }
    // SAFETY: the caller's contract.
    let present = unsafe { &*present };
    let (Some(hand_over), false) = (present.keep, unusable(present)) else {
        return false;
    };
    let keep = |object: *mut c_void| {
        // SAFETY: the runtime takes its own reference to a live object of ours.
        unsafe { hand_over(present.keep_context, object) };
    };
    // First what a server gets, of the frame as the game drew it.
    // SAFETY: the caller's contract; nothing is drawn into the back buffer yet.
    unsafe { super::grab::for_the_server(present, &keep) };
    let now = Instant::now();
    let content = Content {
        servers: shown(present.width, present.height),
        opening: crate::pages::social::opening(now),
        overlay: crate::pages::social::shown(),
        now: Some(now),
    };
    let opening = content.opening.as_ref().is_some_and(|it| it.share > 0.0);
    if opening || content.overlay.as_ref().is_some_and(|it| it.share > 0.0) {
        tally::wanted(What::Overlay);
    }
    if content.servers.is_none() {
        super::phone_screen::off();
    }
    let own = content.opening.is_some() || content.overlay.is_some();
    // SAFETY: the caller's contract.
    let Some((device, list, target)) = (unsafe { lent(present) }) else {
        return false;
    };
    // SAFETY: an open list on `device`; what it reads is kept until it has run.
    unsafe { super::model_screen::frame(device, list, &keep) };
    if !own && content.servers.is_none() {
        return false;
    }
    let mut all = COMPOSE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(compose) = made_for(&mut all, device) else {
        return false;
    };
    // SAFETY: as above; live objects, the back buffer in the state the contract promises.
    unsafe { compose.draw_all(device, list, target, present, frame, content, &keep) }
}

/// What one frame draws.
#[derive(Default)]
pub(super) struct Content<'a> {
    /// What servers' resources show, and the framework's signs over it.
    pub(super) servers: Option<Shown<'a>>,
    /// The place of the player's own overlay until its page covers it, and the overlay.
    pub(super) opening: Option<crate::pages::social::Opening>,
    pub(super) overlay: Option<crate::pages::social::Shown>,
    /// The frame's time, by which these move; now when left out.
    pub(super) now: Option<Instant>,
}

impl Compose {
    /// Record all of `content` into `list`, in the order it lies on the screen: the pages in the
    /// world, the pages over the screen, the framework's signs, and the player's own overlay
    /// last, over everything a server can show. True when something was drawn.
    ///
    /// # Safety
    /// As [`Compose::draw`]; what the list reads is given to `keep`.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn draw_all(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        frame: u64,
        content: Content,
        keep: &dyn Fn(*mut c_void),
    ) -> bool {
        let mut drawn = false;
        if let Some(servers) = content.servers {
            // SAFETY: the caller's contract.
            drawn |=
                unsafe { self.draw_servers(device, list, target, present, frame, servers, keep) };
        }
        let now = content.now.unwrap_or_else(Instant::now);
        let told = |error| {
            tracing::warn!("overlay: a frame was not drawn: {error}");
            false
        };
        let mut own = false;
        if let Some(opening) = &content.opening {
            // SAFETY: the caller's contract.
            own |= unsafe { self.draw_opening(device, list, target, present, opening, now, keep) }
                .unwrap_or_else(told);
        }
        if let Some(overlay) = &content.overlay {
            // SAFETY: the caller's contract.
            own |= unsafe { self.draw_overlay(device, list, target, present, overlay, now, keep) }
                .unwrap_or_else(told);
        }
        if own {
            tally::drawn(What::Overlay, self.overlay.seen());
        }
        drawn | own
    }

    /// Record what servers' resources show, then the framework's signs over it.
    ///
    /// # Safety
    /// As [`Compose::draw_all`].
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_servers(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        frame: u64,
        content: Shown,
        keep: &dyn Fn(*mut c_void),
    ) -> bool {
        // SAFETY: the caller's contract.
        unsafe { super::phone_screen::frame(device, list, content.phone.as_deref(), keep) };
        // The pages in the world first: the pages over the screen stay on top of them.
        // SAFETY: as above.
        let mut drawn =
            unsafe { self.draw_quads(device, list, target, present, &content.duis, keep) };
        if let Some(picture) = content.picture {
            let focused = crate::pages::host::focused();
            // SAFETY: as above.
            drawn |= unsafe { self.draw(device, list, target, present, (picture, focused), keep) }
                .inspect(|drawn| {
                    if *drawn {
                        DRAWN.store(frame, Ordering::Release);
                    }
                })
                .unwrap_or_else(|error| {
                    tracing::warn!("pages (NUI): a frame was not drawn: {error}");
                    false
                });
        }
        // SAFETY: as above; the framework's own signs, over the pages.
        let signs = (content.notice, content.badge);
        drawn | unsafe { self.draw_signs(device, list, target, present, signs, keep) }
    }
}

/// The device, its open list and the back buffer the runtime lends for the call.
///
/// # Safety
/// `present` holds live COM objects, as `romevi_present_v1` says.
pub(super) unsafe fn lent(
    present: &Present,
) -> Option<(&ID3D12Device, &ID3D12GraphicsCommandList, &ID3D12Resource)> {
    // SAFETY: live COM objects the runtime lends for the call; borrowed, not released.
    unsafe {
        Some((
            ID3D12Device::from_raw_borrowed(&present.device)?,
            ID3D12GraphicsCommandList::from_raw_borrowed(&present.list)?,
            ID3D12Resource::from_raw_borrowed(&present.target)?,
        ))
    }
}

/// What one frame draws of servers' resources and the framework's signs.
#[derive(Default)]
pub(super) struct Shown<'a> {
    pub(super) picture: Option<&'a romevi_nui::shm::Shared>,
    pub(super) notice: Option<crate::pages::notice::Shown>,
    pub(super) duis: Vec<crate::pages::dui::Drawn>,
    pub(super) badge: Option<crate::pages::voice_badge::Badge>,
    pub(super) phone: Option<std::sync::Arc<crate::pages::dui::Memory>>,
}

/// What this frame shows, or nothing (then a page on the phone's screen is let go). Over the
/// join's loading screen only the notice of a server's hold (a queue, a check), nothing else of
/// the framework's; under a switch's cover only the cover.
fn shown(width: u32, height: u32) -> Option<Shown<'static>> {
    let notice = crate::pages::notice::shown(std::time::Instant::now());
    let covered = notice
        .as_ref()
        .is_some_and(|notice| notice.place == Place::Whole);
    let hidden = covered || crate::platform::join::hides_ui();
    if hidden && !covered && !crate::pages::notice::holding() {
        return None;
    }
    let shown = if hidden {
        Shown {
            notice,
            ..Shown::default()
        }
    } else {
        Shown {
            picture: crate::pages::host::picture(),
            notice,
            duis: crate::pages::dui::drawn(width, height),
            badge: crate::pages::voice_badge::current(),
            phone: crate::pages::dui::on_phone(),
        }
    };
    let nothing = shown.picture.is_none() && shown.notice.is_none() && shown.duis.is_empty();
    (!nothing || shown.badge.is_some() || shown.phone.is_some()).then_some(shown)
}

impl Compose {
    /// Record the pages in the world into `list`, their drawing objects made the first time
    /// one has a picture to show. True when a surface was drawn.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    unsafe fn draw_quads(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        duis: &[crate::pages::dui::Drawn],
        keep: &dyn Fn(*mut c_void),
    ) -> bool {
        if duis.is_empty() && self.quads.is_none() {
            return false;
        }
        let quads = self.quads.get_or_insert_with(|| {
            Quads::new(device).map_err(|error| {
                tracing::warn!("pages in the world cannot be drawn: {error}");
                error.to_string()
            })
        });
        let Ok(quads) = quads else {
            return false;
        };
        // SAFETY: the caller's contract.
        unsafe { quads.draw(device, list, target, present, duis, keep) }.unwrap_or_else(|error| {
            tracing::warn!("pages in the world: a frame was not drawn: {error}");
            false
        })
    }

    /// Record the pages' draw into `list`: fill the texture again if the picture changed, then
    /// blend it over all of `target`. `keep` is given what the list reads that this does not
    /// hold on to itself.
    ///
    /// # Safety
    /// `list` is open on `device`, and `target` is a render target of `present`'s size and
    /// format in that state.
    pub(super) unsafe fn draw(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        (picture, focused): (&romevi_nui::shm::Shared, bool),
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let peek = picture.peek();
        // While the host writes, what was decided last holds.
        if let Some(peek) = peek {
            self.showing = peek.visible || focused;
        }
        if !self.showing {
            return Ok(false);
        }
        if let Some(peek) = peek
            && self
                .texture
                .as_ref()
                .is_none_or(|t| t.sequence != peek.sequence)
        {
            // Straight from the shared memory into the upload memory; nothing when the host
            // wrote meanwhile (next frame tries again).
            let began = std::time::Instant::now();
            // SAFETY: the caller's contract.
            let taken = unsafe {
                take(
                    device,
                    list,
                    &mut self.texture,
                    &mut self.uploads,
                    picture,
                    (peek, true),
                    keep,
                )
            }?;
            crate::pages::stats::uploaded(began.elapsed(), taken);
        }
        let Some(resource) = self.texture.as_ref().map(|t| t.resource.clone()) else {
            return Ok(false);
        };
        tally::wanted(What::Pages);
        let whole = crate::pages::notice::Panel {
            x: 0,
            y: 0,
            width: present.width,
            height: present.height,
        };
        // SAFETY: the caller's contract.
        let drawn = unsafe { self.blit(device, list, target, present, &resource, whole, keep) }?;
        if drawn {
            let moves = picture.frames_wanted();
            let seen = self.texture.as_ref().map(|held| Seen::of(held, moves));
            tally::drawn(What::Pages, seen);
        }
        Ok(drawn)
    }

    /// Record the notice's draw into `list`: its picture drawn again if its words or the frame's
    /// size changed, then blended over its panel of `target`.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    pub(super) unsafe fn draw_notice(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        shown: crate::pages::notice::Shown,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let panel = crate::pages::notice::place(&shown, present.width, present.height);
        if panel.width == 0 || panel.height == 0 {
            return Ok(false);
        }
        let current = self
            .notice
            .as_ref()
            .is_some_and(|(_, drawn, made)| *drawn == shown && *made == panel);
        if !current {
            let Some(pixels) = crate::pages::notice::paint_shown(&shown, panel.width, panel.height)
            else {
                static TOLD: std::sync::atomic::AtomicBool =
                    std::sync::atomic::AtomicBool::new(false);
                if !TOLD.swap(true, Ordering::AcqRel) {
                    tracing::warn!("the framework's notice cannot be drawn: no text from GDI");
                }
                return Ok(false);
            };
            let mut texture = self.notice.take().map(|(texture, _, _)| texture);
            // SAFETY: the caller's contract.
            let uploaded = unsafe {
                upload(
                    device,
                    list,
                    &mut texture,
                    &mut self.notice_uploads,
                    &mut |memory, pitch| copy_rows(&pixels, panel.width, memory, pitch),
                    Fill::whole(panel.width, panel.height),
                    keep,
                )
            };
            if let Err(error) = uploaded {
                // A list still running may read it.
                if let Some(old) = texture {
                    keep(old.resource.as_raw());
                }
                return Err(error);
            }
            let Some(texture) = texture else {
                return Ok(false);
            };
            self.notice = Some((texture, shown, panel));
        }
        let Some(resource) = self.notice.as_ref().map(|(t, _, _)| t.resource.clone()) else {
            return Ok(false);
        };
        // SAFETY: the caller's contract.
        unsafe { self.blit(device, list, target, present, &resource, panel, keep) }
    }

    /// Blend `resource` (a picture in the pixel-shader-resource state) over `rect` of `target`.
    ///
    /// # Safety
    /// As [`Compose::draw`]; `rect` lies within the frame.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn blit(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        resource: &ID3D12Resource,
        rect: crate::pages::notice::Panel,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let through = (viewport(rect), scissor(rect));
        // SAFETY: the caller's contract.
        unsafe { self.blit_through(device, list, target, present, resource, through, keep) }
    }

    /// Blend `resource` (a picture in the pixel-shader-resource state) over a viewport of
    /// `target`, as much of it as the scissor lets through.
    ///
    /// # Safety
    /// As [`Compose::draw`]; the scissor lies within the frame.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn blit_through(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        resource: &ID3D12Resource,
        (viewport, scissor): (D3D12_VIEWPORT, RECT),
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let format = DXGI_FORMAT(present.format as i32);
        let Some(pipeline) = self.pipelines.get(device, format) else {
            return Ok(false);
        };
        let slot = self.next % VIEWS;
        self.next = self.next.wrapping_add(1);
        // SAFETY: slots of our own heaps; live objects; an open list; the back buffer is a
        // render target in that state, as the contract says.
        unsafe {
            let view_cpu = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: self.views.GetCPUDescriptorHandleForHeapStart().ptr
                    + (slot * self.view_step) as usize,
            };
            let view_gpu = D3D12_GPU_DESCRIPTOR_HANDLE {
                ptr: self.views.GetGPUDescriptorHandleForHeapStart().ptr
                    + u64::from(slot * self.view_step),
            };
            let target_cpu = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: self.targets.GetCPUDescriptorHandleForHeapStart().ptr
                    + (slot * self.target_step) as usize,
            };
            device.CreateShaderResourceView(resource, Some(&picture_view()), view_cpu);
            device.CreateRenderTargetView(target, None, target_cpu);
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetGraphicsRootSignature(&self.pipelines.root);
            list.SetPipelineState(&pipeline);
            list.SetGraphicsRootDescriptorTable(0, view_gpu);
            let constants = [present.paper_white.to_bits(), u32::from(present.color == 1)];
            list.SetGraphicsRoot32BitConstants(
                1,
                constants.len() as u32,
                constants.as_ptr().cast(),
                0,
            );
            list.OMSetRenderTargets(1, Some(&target_cpu), false, None);
            list.RSSetViewports(&[viewport]);
            list.RSSetScissorRects(&[scissor]);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list.DrawInstanced(TRIANGLE_VERTICES, 1, 0, 0);
        }
        keep(resource.as_raw());
        Ok(true)
    }
}

fn unusable(present: &Present) -> bool {
    (present.size as usize) < std::mem::size_of::<Present>()
        || present.version != VERSION
        || present.device.is_null()
        || present.list.is_null()
        || present.target.is_null()
        || present.width == 0
        || present.height == 0
        || present.keep.is_none()
}

/// The drawing objects for `device`, made the first time; none when they cannot be made (and never
/// are tried again). Those of another device stay: lists the graphics card has not run yet read
/// them, and nobody here knows when it has.
fn made_for<'a>(all: &'a mut Vec<Compose>, device: &ID3D12Device) -> Option<&'a mut Compose> {
    let raw = device.as_raw() as usize;
    let at = match all.iter().position(|compose| compose.device == raw) {
        Some(at) => at,
        None => match Compose::new(device) {
            Ok(made) => {
                all.push(made);
                all.len() - 1
            }
            Err(error) => {
                tracing::warn!("pages (NUI) cannot be drawn: {error}");
                BROKEN.store(true, Ordering::Release);
                return None;
            }
        },
    };
    all.get_mut(at)
}

/// A view of a picture: one level, BGRA.
pub(super) fn picture_view() -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV {
                MostDetailedMip: 0,
                MipLevels: 1,
                ..Default::default()
            },
        },
    }
}

/// The viewport over `rect`.
pub(super) fn viewport(rect: crate::pages::notice::Panel) -> D3D12_VIEWPORT {
    D3D12_VIEWPORT {
        TopLeftX: rect.x as f32,
        TopLeftY: rect.y as f32,
        Width: rect.width as f32,
        Height: rect.height as f32,
        MinDepth: 0.0,
        MaxDepth: 1.0,
    }
}

/// The scissor rectangle of `rect`.
pub(super) fn scissor(rect: crate::pages::notice::Panel) -> RECT {
    RECT {
        left: rect.x as i32,
        top: rect.y as i32,
        right: (rect.x + rect.width) as i32,
        bottom: (rect.y + rect.height) as i32,
    }
}
