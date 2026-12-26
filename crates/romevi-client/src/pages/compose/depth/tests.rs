// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which depth picture is followed, which copy counts, and on Windows' software device: a page
//! in the world behind what the game drew nearer to the camera.

use romevi_nui::shm::Shared;
use windows::core::Interface;

use super::super::Present;
use super::super::device::Compose;
use super::super::overlay_tests::{BLUE, RED, SIDE, Stage, one_software_device, resource};
use super::super::tests::keep;
use super::super::world::World;
use super::follow::*;
use super::shape::Shape;
use super::*;
use crate::pages::dui::{Drawn, Memory};

/// The distances of the camera of these tests, in metres.
const NEAR: f32 = 0.05;
const FAR: f32 = 10_000.0;

fn eye(x: f32) -> Eye {
    Eye {
        position: [x, 0.0, 0.0],
        right: [1.0, 0.0, 0.0],
        up: [0.0, 0.0, 1.0],
        forward: [0.0, 1.0, 0.0],
        half: [1.0, 1.0],
        jitter: [0.0, 0.0],
        near: NEAR,
        far: FAR,
        size: [SIDE / 2, SIDE / 2],
    }
}

fn depth_desc(width: u64, height: u32) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width,
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_R32G8X24_TYPELESS,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
        ..Default::default()
    }
}

#[test]
fn the_most_used_picture_is_followed_and_kept() {
    assert_eq!(choose(None, &[]), None);
    assert_eq!(choose(None, &[(1, 40), (2, 170), (3, 90)]), Some(2));
    // A little behind for a while: still the one.
    assert_eq!(choose(Some(1), &[(1, 90), (2, 170)]), Some(1));
    assert_eq!(choose(Some(1), &[(1, 80), (2, 170)]), Some(2));
    // A window without any (a loading screen) changes nothing.
    assert_eq!(choose(Some(1), &[]), Some(1));
}

#[test]
fn only_a_picture_the_world_fits_in_counts() {
    let size = [1280, 720];
    assert!(Shape::of(&depth_desc(1280, 720), size).is_some());
    // Room for more than is drawn now.
    assert!(Shape::of(&depth_desc(1920, 1080), size).is_some());
    // A shadow map, a smaller helper, and one much larger.
    assert!(Shape::of(&depth_desc(640, 360), size).is_none());
    assert!(Shape::of(&depth_desc(4096, 4096), size).is_none());
    let several = D3D12_RESOURCE_DESC {
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 4,
            Quality: 0,
        },
        ..depth_desc(1280, 720)
    };
    assert!(Shape::of(&several, size).is_none());
    let coarse = D3D12_RESOURCE_DESC {
        Format: DXGI_FORMAT_R16_TYPELESS,
        ..depth_desc(1280, 720)
    };
    assert!(Shape::of(&coarse, size).is_none());
}

/// A device's texture, for the slots of [`Follow`].
fn slot(stage: &Stage) -> Slot {
    Slot {
        texture: resource(
            &stage.device,
            D3D12_HEAP_TYPE_DEFAULT,
            &depth_desc(4, 4),
            D3D12_RESOURCE_STATE_COMMON,
        ),
        eye: None,
        written: 0,
    }
}

#[test]
fn a_copy_counts_once_its_list_is_submitted() {
    let _one = one_software_device();
    let stage = Stage::new();
    let mut follow = Follow::new();
    follow.shape = Shape::of(&depth_desc(4, 4), [4, 4]);
    let shown = |follow: &mut Follow| match follow.state(None) {
        State::Behind(held) => Some(held.eye.position[0]),
        State::Wait | State::Over => None,
    };
    for frame in 0..MOST_SLOTS {
        assert_eq!(follow.slot_for(&eye(frame as f32)), Some(Place::New));
        follow.slots.push(slot(&stage));
        follow.recorded(100 + frame, frame, eye(frame as f32));
    }
    // Recorded alone is nothing yet, and the page waits.
    assert!(matches!(follow.state(None), State::Wait));
    // Every slot waits for its list: the next frame's copy is left out.
    assert_eq!(follow.slot_for(&eye(9.0)), None);
    follow.submitted(100);
    assert_eq!(shown(&mut follow), Some(0.0));
    // The one shown is not written over; the same frame's again goes in its own.
    assert_eq!(follow.slot_for(&eye(9.0)), None);
    assert_eq!(follow.slot_for(&eye(2.0)), Some(Place::Kept(2)));
    follow.submitted(101);
    assert_eq!(shown(&mut follow), Some(1.0));
    assert_eq!(follow.slot_for(&eye(9.0)), Some(Place::Kept(0)));
    // An old copy counts only for a camera that stands still.
    follow.presents += FRESH + 1;
    assert_eq!(shown(&mut follow), None);
    assert!(matches!(
        follow.state(Some(&View::from(&eye(1.0)))),
        State::Behind(_)
    ));
}

#[test]
fn without_any_depth_the_pages_are_drawn_over_after_a_moment() {
    let mut follow = Follow::new();
    assert!(matches!(follow.state(None), State::Wait));
    for _ in 0..PATIENCE {
        follow.presented();
    }
    assert!(matches!(follow.state(None), State::Over));
    // A device that cannot be followed is not waited for.
    let mut refused = Follow::new();
    refused.refused = true;
    assert!(matches!(refused.state(None), State::Over));
}

/// The game's reversed depth of something `metres` ahead.
fn stored(metres: f32) -> f32 {
    NEAR * (FAR - metres) / (metres * (FAR - NEAR))
}

/// The game's part of a frame: its depth picture cleared to `far_away`, with something `nearer`
/// over the upper half, then given to be read, in a list of its own.
fn the_game_draws(
    stage: &Stage,
    source: &ID3D12Resource,
    nearer: f32,
    far_away: f32,
    eye: Eye,
) -> Vec<windows::core::IUnknown> {
    // SAFETY: objects of this test's own, kept by the caller until the list has run.
    unsafe {
        let views: ID3D12DescriptorHeap = stage
            .device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_DSV,
                NumDescriptors: 1,
                ..Default::default()
            })
            .unwrap();
        let view = views.GetCPUDescriptorHandleForHeapStart();
        let how = D3D12_DEPTH_STENCIL_VIEW_DESC {
            Format: DXGI_FORMAT_D32_FLOAT_S8X24_UINT,
            ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        stage
            .device
            .CreateDepthStencilView(source, Some(&how), view);
        let allocator: ID3D12CommandAllocator = stage
            .device
            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            .unwrap();
        let list: ID3D12GraphicsCommandList7 = stage
            .device
            .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
            .unwrap();
        let reading = (
            D3D12_BARRIER_SYNC_PIXEL_SHADING,
            D3D12_BARRIER_ACCESS_SHADER_RESOURCE,
            D3D12_BARRIER_LAYOUT_SHADER_RESOURCE,
        );
        let drawing = (
            D3D12_BARRIER_SYNC_DEPTH_STENCIL,
            D3D12_BARRIER_ACCESS_DEPTH_STENCIL_WRITE,
            D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE,
        );
        turn(&list, source, reading, drawing, eye);
        let upper = windows::Win32::Foundation::RECT {
            left: 0,
            top: 0,
            right: source.GetDesc().Width as i32,
            bottom: source.GetDesc().Height as i32 / 2,
        };
        list.ClearDepthStencilView(view, D3D12_CLEAR_FLAG_DEPTH, stored(far_away), 0, None);
        list.ClearDepthStencilView(
            view,
            D3D12_CLEAR_FLAG_DEPTH,
            stored(nearer),
            0,
            Some(&[upper]),
        );
        turn(&list, source, drawing, reading, eye);
        list.Close().unwrap();
        stage
            .queue
            .ExecuteCommandLists(&[Some(list.cast().unwrap())]);
        vec![
            views.cast().unwrap(),
            allocator.cast().unwrap(),
            list.cast().unwrap(),
        ]
    }
}

type Side = (
    D3D12_BARRIER_SYNC,
    D3D12_BARRIER_ACCESS,
    D3D12_BARRIER_LAYOUT,
);

/// A barrier of the game's through the list's own method, and what the followed method does with
/// it when a camera reads (there is no game here to read one from).
///
/// # Safety
/// `list` is open and `source` is as `from` says.
unsafe fn turn(
    list: &ID3D12GraphicsCommandList7,
    source: &ID3D12Resource,
    from: Side,
    to: Side,
    eye: Eye,
) {
    // SAFETY: borrowed pointers that live through the calls.
    unsafe {
        let barrier = D3D12_TEXTURE_BARRIER {
            SyncBefore: from.0,
            SyncAfter: to.0,
            AccessBefore: from.1,
            AccessAfter: to.1,
            LayoutBefore: from.2,
            LayoutAfter: to.2,
            pResource: std::mem::transmute_copy(source),
            Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE {
                IndexOrFirstMipLevel: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                ..Default::default()
            },
            Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
        };
        list.Barrier(&[D3D12_BARRIER_GROUP {
            Type: D3D12_BARRIER_TYPE_TEXTURE,
            NumBarriers: 1,
            Anonymous: D3D12_BARRIER_GROUP_0 {
                pTextureBarriers: &barrier,
            },
        }]);
        hook::used(list.as_raw(), &barrier, eye);
    }
}

/// A page that fills the picture, `metres` ahead.
fn page(metres: f32) -> [[f32; 4]; 4] {
    [[-1.0, 1.0], [1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]]
        .map(|[x, y]| [x * metres, y * metres, metres / 2.0, metres])
}

fn draw(
    stage: &Stage,
    compose: &mut Compose,
    present: &Present,
    list: &ID3D12GraphicsCommandList,
    world: &World,
) -> bool {
    // SAFETY: the frame's own list of kept objects, alive until it has run; an open list.
    unsafe {
        let hand_over = |object: *mut std::ffi::c_void| keep(present.keep_context, object);
        compose.draw_quads(
            &stage.device,
            list,
            &stage.target,
            present,
            world,
            &hand_over,
        )
    }
}

#[test]
fn a_page_in_the_world_is_behind_what_is_nearer() {
    let _one = one_software_device();
    let mut stage = Stage::new();
    let mut compose = Compose::new(&stage.device).unwrap();
    let shared = Shared::create().unwrap();
    assert!(shared.write(1, 1, true, &RED));
    let memory = std::sync::Arc::new(Memory(shared));
    let at = |metres: f32, depth: Option<WorldDepth>| World {
        duis: vec![Drawn {
            id: 1,
            memory: std::sync::Arc::clone(&memory),
            quads: vec![page(metres)],
        }],
        depth,
    };
    want(true);
    // The first frame follows the device; with no depth yet the page is over everything.
    let (_, looks) = stage
        .frame(|stage, present, list| draw(stage, &mut compose, present, list, &at(10.0, None)));
    assert_eq!(looks, [RED; 4]);
    if follow().refused {
        eprintln!("this software device has no enhanced barriers: nothing more to test here");
        want(false);
        return;
    }
    let source = resource(
        &stage.device,
        D3D12_HEAP_TYPE_DEFAULT,
        &depth_desc(u64::from(SIDE / 2), SIDE / 2),
        D3D12_RESOURCE_STATE_COMMON,
    );
    // From the common state to the layout the game's barriers start in.
    let mut ran = Vec::new();
    // SAFETY: an open list of this test's own.
    stage.frame(|_, _, list| unsafe {
        let list: ID3D12GraphicsCommandList7 = list.cast().unwrap();
        turn(
            &list,
            &source,
            (
                D3D12_BARRIER_SYNC_NONE,
                D3D12_BARRIER_ACCESS_NO_ACCESS,
                D3D12_BARRIER_LAYOUT_COMMON,
            ),
            (
                D3D12_BARRIER_SYNC_PIXEL_SHADING,
                D3D12_BARRIER_ACCESS_SHADER_RESOURCE,
                D3D12_BARRIER_LAYOUT_SHADER_RESOURCE,
            ),
            eye(0.0),
        );
        false
    });
    // The frame's list was made before the device was followed, and opened after.
    let reopened = hook::heard().calls;
    assert!(reopened > 0, "a list opened again is not heard");
    // Seen for a while, it is the one followed.
    ran.push(the_game_draws(&stage, &source, 5.0, 50.0, eye(0.0)));
    assert!(hook::heard().calls > reopened, "a new list is not heard");
    for _ in 0..WINDOW {
        presented();
    }
    assert_eq!(follow().main, Some(source.as_raw() as usize));
    let mut looks_at = |stage: &mut Stage, metres: f32, frame: f32| {
        // The game's list, then the frame's, which waits until both have run.
        ran.push(the_game_draws(stage, &source, 5.0, 50.0, eye(frame)));
        let State::Behind(held) = state(None) else {
            panic!("the depth was not copied");
        };
        assert_eq!(held.eye, eye(frame));
        let world = at(metres, Some(held));
        stage
            .frame(|stage, present, list| draw(stage, &mut compose, present, list, &world))
            .1
    };
    // Nearer than both, between the two, behind both; twice round the slots.
    for round in 0..3 {
        let frame = round as f32 * 3.0;
        assert_eq!(looks_at(&mut stage, 2.0, frame), [RED; 4]);
        assert_eq!(
            looks_at(&mut stage, 10.0, frame + 1.0),
            [BLUE, BLUE, RED, RED]
        );
        assert_eq!(looks_at(&mut stage, 60.0, frame + 2.0), [BLUE; 4]);
    }
    // A page right on what is behind it is not lost in it.
    assert_eq!(looks_at(&mut stage, 50.05, 20.0), [BLUE, BLUE, RED, RED]);
    want(false);
}
