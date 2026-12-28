// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::super::overlay_tests::{Stage, resource};
use super::super::tests::keep;
use super::*;

fn target(width: u64, height: u32, format: DXGI_FORMAT) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width,
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
        ..Default::default()
    }
}

#[test]
fn only_a_target_twice_as_tall_as_wide_is_the_phones_screen() {
    assert!(is_screen(&target(512, 1024, DXGI_FORMAT_R8G8B8A8_TYPELESS)));
    assert!(!is_screen(&target(
        1024,
        512,
        DXGI_FORMAT_R8G8B8A8_TYPELESS
    )));
    assert!(!is_screen(&target(
        512,
        1024,
        DXGI_FORMAT_R16G16B16A16_FLOAT
    )));
    let sampled = D3D12_RESOURCE_DESC {
        Flags: D3D12_RESOURCE_FLAG_NONE,
        ..target(512, 1024, DXGI_FORMAT_R8G8B8A8_TYPELESS)
    };
    assert!(!is_screen(&sampled));
}

/// A list's barrier that ends the game's drawing on `target`, as the runtimes write it.
fn drawing_ends(target: &ID3D12Resource) -> D3D12_TEXTURE_BARRIER {
    D3D12_TEXTURE_BARRIER {
        SyncBefore: D3D12_BARRIER_SYNC_RENDER_TARGET,
        SyncAfter: D3D12_BARRIER_SYNC_PIXEL_SHADING,
        AccessBefore: D3D12_BARRIER_ACCESS_RENDER_TARGET,
        AccessAfter: D3D12_BARRIER_ACCESS_SHADER_RESOURCE,
        LayoutBefore: D3D12_BARRIER_LAYOUT_RENDER_TARGET,
        LayoutAfter: D3D12_BARRIER_LAYOUT_SHADER_RESOURCE,
        // SAFETY: a borrowed pointer; the barrier never releases it.
        pResource: unsafe { std::mem::transmute_copy(target) },
        Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE {
            IndexOrFirstMipLevel: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
            ..Default::default()
        },
        Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
    }
}

/// On Direct3D 12's software device: the game's screen is copied into ours as the game is done with
/// it, waits while a page is there, and comes back after it. A frame shows ours each time.
#[test]
fn the_games_screen_goes_through_ours_and_comes_back_after_a_page() {
    let _one = super::super::overlay_tests::one_software_device();
    let mut stage = Stage::new();
    // SAFETY: this test's own device.
    unsafe { depth::install(&stage.device) };
    if depth::refused() {
        eprintln!("this software device has no enhanced barriers: nothing to test here");
        return;
    }
    let (width, height) = size_of_ours();
    let made = D3D12_RESOURCE_DESC {
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        ..target(width, height, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB)
    };
    let heap = D3D12_HEAP_TYPE_DEFAULT;
    let game = resource(&stage.device, heap, &made, D3D12_RESOURCE_STATE_COMMON);
    let shown = screen_texture(&stage.device, PHONE_SCREEN).unwrap();
    let games = screen_texture(&stage.device, PHONE_SCREEN).unwrap();
    phone_copy::into(&shown, &games);
    phone_copy::keep_target(&game, &made);
    // SAFETY: plain creation on this test's own device.
    let views: ID3D12DescriptorHeap = unsafe {
        stage
            .device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 1,
                ..Default::default()
            })
            .unwrap()
    };
    // The game draws its screen in one colour, ends it with its barrier, and the frame shows ours.
    let mut one = |colour: [f32; 4], back: bool| {
        let (_, looks) = stage.frame(|stage, present, list| {
            // SAFETY: an open list on the device; every texture is in the state it is used in, and
            // lives until the list has run.
            unsafe {
                let seven: ID3D12GraphicsCommandList7 = list.cast().unwrap();
                let view = views.GetCPUDescriptorHandleForHeapStart();
                let plain = D3D12_RENDER_TARGET_VIEW_DESC {
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
                    ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                };
                let ends = drawing_ends(&game);
                let begins = D3D12_TEXTURE_BARRIER {
                    SyncBefore: D3D12_BARRIER_SYNC_NONE,
                    SyncAfter: ends.SyncBefore,
                    AccessBefore: D3D12_BARRIER_ACCESS_NO_ACCESS,
                    AccessAfter: ends.AccessBefore,
                    LayoutBefore: D3D12_BARRIER_LAYOUT_UNDEFINED,
                    LayoutAfter: ends.LayoutBefore,
                    ..drawing_ends(&game)
                };
                depth::plain_barrier(&seven, &begins);
                stage
                    .device
                    .CreateRenderTargetView(&game, Some(&plain), view);
                list.ClearRenderTargetView(view, &colour, None);
                depth::plain_barrier(&seven, &ends);
                assert!(phone_copy::ended(seven.as_raw(), &ends));
                if back {
                    phone_copy::copy(list, &games, &shown);
                }
                let hand_over = |object: *mut c_void| keep(present.keep_context, object);
                let mut all = COMPOSE.lock().unwrap_or_else(|e| e.into_inner());
                let compose = drawing(&mut all, &stage.device).unwrap();
                let whole = Panel {
                    x: 0,
                    y: 0,
                    width: present.width,
                    height: present.height,
                };
                let (device, target) = (&stage.device, &stage.target);

                let views = Views {
                    source: D3D12_SHADER_RESOURCE_VIEW_DESC {
                        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        ..picture_view()
                    },
                    target: None,
                    format: DXGI_FORMAT(present.format as i32),
                    clears: false,
                };
                let through = (viewport(whole), scissor(whole));
                compose.record(
                    device,
                    list,
                    target,
                    Some(&shown),
                    (&views, [present.paper_white.to_bits(), 0]),
                    through,
                    &hand_over,
                )
            }
        });
        looks
    };
    // In a frame's order: blue, green, red, alpha.
    let (red, green) = ([1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0]);
    let all = |looks: [[u8; 4]; 4], colour| {
        assert!(looks.iter().all(|look| *look == colour), "{looks:?}");
    };
    all(one(red, false), [0, 0, 255, 255]);
    phone_copy::page_shows(true);
    all(one(green, false), [0, 0, 255, 255]);
    phone_copy::page_shows(false);
    all(one(green, true), [0, 255, 0, 255]);
    phone_copy::forget();
}
