// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A DUI's picture taken into its texture on the software device, and read back: only what
//! changed is copied, and a DUI made again under its number shows its new memory alone.

use std::sync::Arc;

use romevi_nui::shm::{Part, Shared};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::super::device::transition;
use super::super::overlay_tests::{Looks, RED, SIDE, Stage, one_software_device};
use super::super::tests::keep;
use super::*;

/// The bands of a test picture, top to bottom: one for each place [`Stage::frame`] looks at.
const BANDS: u32 = 4;
/// Colours, as the frame's pixels are: blue, green, red, alpha. None is the frame's own blue.
const GREEN: [u8; 4] = [0, 255, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const GREY: [u8; 4] = [128, 128, 128, 255];
/// The number the DUIs of these tests have.
const DUI: u32 = 7;

/// The pixels of a picture one pixel wide and as tall as the frame, in [`BANDS`] bands.
fn bands(colours: [[u8; 4]; BANDS as usize]) -> Vec<u8> {
    (0..SIDE)
        .flat_map(|row| colours[(row * BANDS / SIDE) as usize])
        .collect()
}

/// DUI [`DUI`] with new memory, its host having written each of `pictures` in turn.
fn dui(pictures: &[[[u8; 4]; BANDS as usize]]) -> Drawn {
    let memory = Shared::create_sized(1, SIDE).unwrap();
    for picture in pictures {
        assert!(memory.write(1, SIDE, true, &bands(*picture)));
    }
    Drawn {
        id: DUI,
        memory: Arc::new(Memory(memory)),
        quads: Vec::new(),
    }
}

/// `texture`, one pixel wide, copied into the left column of `frame`.
///
/// # Safety
/// `list` is open; `texture` rests readable by pixel shaders, `frame` is a render target; both
/// live until the list has run.
unsafe fn copy_to_frame(
    list: &ID3D12GraphicsCommandList,
    texture: &ID3D12Resource,
    frame: &ID3D12Resource,
) {
    let location = |resource: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: a borrowed pointer the location never releases.
        pResource: unsafe { std::mem::transmute_copy(resource) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            SubresourceIndex: 0,
        },
    };
    let (readable, read) = (
        D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        D3D12_RESOURCE_STATE_COPY_SOURCE,
    );
    let (drawn_on, written) = (
        D3D12_RESOURCE_STATE_RENDER_TARGET,
        D3D12_RESOURCE_STATE_COPY_DEST,
    );
    // SAFETY: the caller's contract.
    unsafe {
        list.ResourceBarrier(&[
            transition(texture, readable, read),
            transition(frame, drawn_on, written),
        ]);
        list.CopyTextureRegion(&location(frame), 0, 0, 0, &location(texture), None);
        list.ResourceBarrier(&[
            transition(texture, read, readable),
            transition(frame, written, drawn_on),
        ]);
    }
}

/// One frame: `dui`'s picture taken into its texture, then that read back.
fn shown(stage: &mut Stage, quads: &mut Quads, dui: &Drawn) -> Looks {
    let (_, looks) = stage.frame(|stage, present, list| {
        // SAFETY: `kept` is the frame's own list, alive until it has run.
        let hand_over = |object: *mut c_void| unsafe { keep(present.keep_context, object) };
        // SAFETY: an open list on the device; what it reads is kept until it has run.
        unsafe {
            let texture = quads
                .picture(&stage.device, list, dui, &hand_over)
                .unwrap()
                .expect("the DUI's picture is taken");
            copy_to_frame(list, &texture, &stage.target);
            hand_over(texture.as_raw());
        }
        true
    });
    looks
}

#[test]
fn a_dui_s_new_picture_brings_what_changed_and_keeps_the_rest() {
    let _one = one_software_device();
    let mut stage = Stage::new();
    let mut quads = Quads::new(&stage.device).unwrap();
    let dui = dui(&[[RED, GREEN, WHITE, GREY]]);
    let first = dui.memory.0.peek().unwrap();
    assert_eq!(
        shown(&mut stage, &mut quads, &dui),
        [RED, GREEN, WHITE, GREY]
    );

    assert!(
        dui.memory
            .0
            .write(1, SIDE, true, &bands([RED, GREEN, RED, GREY]))
    );
    let changed = dui
        .memory
        .0
        .changed_since(first.sequence, dui.memory.0.peek().unwrap());
    let third_band = Part {
        left: 0,
        top: SIDE / 2,
        right: 1,
        bottom: SIDE * 3 / 4,
    };
    assert_eq!(changed, Some(third_band), "only the third band is taken");
    assert_eq!(shown(&mut stage, &mut quads, &dui), [RED, GREEN, RED, GREY]);
}

#[test]
fn a_dui_made_again_under_its_number_shows_only_its_new_memory() {
    let _one = one_software_device();
    let mut stage = Stage::new();
    let mut quads = Quads::new(&stage.device).unwrap();
    let old = dui(&[[RED; BANDS as usize]]);
    assert_eq!(shown(&mut stage, &mut quads, &old), [RED; BANDS as usize]);
    drop(old);

    // Its picture has the number the old one's had.
    let remade = dui(&[[GREEN; BANDS as usize]]);
    assert_eq!(
        shown(&mut stage, &mut quads, &remade),
        [GREEN; BANDS as usize]
    );
    drop(remade);

    // Its newest picture differs from the one before it in its top band alone, and is numbered
    // past the one held: the rest is still taken from it.
    let again = dui(&[[GREY; BANDS as usize], [WHITE, GREY, GREY, GREY]]);
    assert_eq!(
        shown(&mut stage, &mut quads, &again),
        [WHITE, GREY, GREY, GREY]
    );
}
