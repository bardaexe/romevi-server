// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::ffi::c_void;

use romevi_nui::shm::Shared;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory4};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::Interface;

use super::device::{Compose, transition};
use super::draw::{drawn_lately, present};
use super::upload::UPLOADS;
use super::{Present, VERSION};

pub(super) unsafe extern "C" fn keep(context: *mut c_void, object: *mut c_void) {
    // SAFETY: the test's own list of objects, and a live object.
    let (kept, object) = unsafe {
        (
            &mut *context.cast::<Vec<windows::core::IUnknown>>(),
            windows::core::IUnknown::from_raw_borrowed(&object),
        )
    };
    kept.extend(object.cloned());
}

pub(super) fn present_for(
    target: &ID3D12Resource,
    kept: &mut Vec<windows::core::IUnknown>,
) -> Present {
    Present {
        size: std::mem::size_of::<Present>() as u32,
        version: VERSION,
        device: std::ptr::null_mut(),
        list: std::ptr::null_mut(),
        target: target.as_raw(),
        format: DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
        width: 4,
        height: 4,
        color: 0,
        paper_white: 200.0,
        keep: Some(keep),
        keep_context: (kept as *mut Vec<windows::core::IUnknown>).cast(),
    }
}

#[test]
fn a_frame_the_runtime_does_not_describe_fully_is_left_alone() {
    // SAFETY: null, and a struct of the wrong size or version: nothing is read past them.
    unsafe {
        assert!(!present(std::ptr::null()));
        let mut short = std::mem::zeroed::<Present>();
        short.size = 8;
        assert!(!present(&short));
    }
    assert!(!drawn_lately());
}

/// The tests that count presented frames, one at a time.
pub(crate) static FRAME_COUNT: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn described() -> Present {
    // SAFETY: every field of `Present` may be zero (null pointers, no `keep`).
    let mut described = unsafe { std::mem::zeroed::<Present>() };
    described.size = std::mem::size_of::<Present>() as u32;
    described.version = VERSION;
    described
}

#[test]
fn nothing_is_presented_and_no_frame_counted_with_the_drawing_layer_off() {
    let _one = FRAME_COUNT.lock().unwrap_or_else(|e| e.into_inner());
    crate::platform::settings::set_drawing_layer(false);
    let frames = super::draw::frames();
    let described = described();
    // SAFETY: a struct of the right size and version; with the layer off nothing of it is read.
    assert!(!unsafe { present(&described) });
    assert_eq!(super::draw::frames(), frames, "no frame is counted");
    assert!(
        !crate::pages::host::start(),
        "the pages' host is not started"
    );
    crate::platform::settings::set_drawing_layer(true);
}

#[test]
fn nothing_is_drawn_while_the_join_hides_the_ui() {
    let _one = FRAME_COUNT.lock().unwrap_or_else(|e| e.into_inner());
    crate::platform::join::set_loading(true);
    let frames = super::draw::frames();
    // SAFETY: a struct of the right size and version; hidden, nothing of it is read.
    unsafe {
        let mut described = std::mem::zeroed::<Present>();
        described.size = std::mem::size_of::<Present>() as u32;
        described.version = VERSION;
        assert!(!present(&described));
    }
    assert!(super::draw::frames() > frames, "the frame is still counted");
    assert!(!drawn_lately());
    crate::platform::join::set_loading(false);
}

/// The pages' picture blended over a frame on Direct3D 12's software device (WARP), read
/// back: premultiplied alpha over what the game drew, and nothing when nothing shows.
#[test]
fn the_pages_are_blended_over_the_frame() {
    let _one = super::overlay_tests::one_software_device();
    // SAFETY: plain Direct3D 12 on objects of this test, waited on before reading.
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
        let adapter: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).unwrap();
        let device = device.unwrap();
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })
            .unwrap();
        let allocator: ID3D12CommandAllocator = device
            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            .unwrap();
        // The game's frame: 4x4, opaque blue.
        let mut target: Option<ID3D12Resource> = None;
        let blue = D3D12_CLEAR_VALUE {
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Anonymous: D3D12_CLEAR_VALUE_0 {
                Color: [0.0, 0.0, 1.0, 1.0],
            },
        };
        device
            .CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_DEFAULT,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: 4,
                    Height: 4,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                Some(&blue),
                &mut target,
            )
            .unwrap();
        let target = target.unwrap();
        let mut readback: Option<ID3D12Resource> = None;
        device
            .CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_READBACK,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: 4 * 256,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut readback,
            )
            .unwrap();
        let readback = readback.unwrap();
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        let event = CreateEventW(None, false, false, None).unwrap();
        let mut fenced = 0;
        let rtvs: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 1,
                ..Default::default()
            })
            .unwrap();
        let rtv = rtvs.GetCPUDescriptorHandleForHeapStart();
        device.CreateRenderTargetView(&target, None, rtv);

        // The pages: a 2x2 picture, red at half (premultiplied), stretched over the frame.
        // The game's memory and the host's are one: here the test writes it.
        let game = Shared::create().unwrap();
        let host = &game;
        assert!(host.write(2, 2, true, &[0, 0, 128, 128].repeat(4)));

        let mut compose = Compose::new(&device).unwrap();
        let mut frame = |compose: &mut Compose, picture: (&Shared, bool)| -> (bool, [u8; 4]) {
            allocator.Reset().unwrap();
            let list: ID3D12GraphicsCommandList = device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
                .unwrap();
            list.ClearRenderTargetView(rtv, &[0.0, 0.0, 1.0, 1.0], None);
            let mut kept = Vec::new();
            let present = present_for(&target, &mut kept);
            let keep_one = |object: *mut c_void| keep(present.keep_context, object);
            let drawn = compose
                .draw(&device, &list, &target, &present, picture, &keep_one)
                .unwrap();
            list.ResourceBarrier(&[transition(
                &target,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&readback),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            Width: 4,
                            Height: 4,
                            Depth: 1,
                            RowPitch: 256,
                        },
                    },
                },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&target),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    SubresourceIndex: 0,
                },
            };
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            list.ResourceBarrier(&[transition(
                &target,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
            )]);
            list.Close().unwrap();
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            fenced += 1;
            queue.Signal(&fence, fenced).unwrap();
            fence.SetEventOnCompletion(fenced, event).unwrap();
            WaitForSingleObject(event, INFINITE);
            let mut data = std::ptr::null_mut();
            readback.Map(0, None, Some(&mut data)).unwrap();
            // The middle of the frame, (2, 2).
            let mut pixel = [0u8; 4];
            std::ptr::copy_nonoverlapping(
                data.cast::<u8>().add(2 * 256 + 2 * 4),
                pixel.as_mut_ptr(),
                4,
            );
            readback.Unmap(0, None);
            drop(kept);
            (drawn, pixel)
        };

        // Shown: red at half over blue, B = 255 * (1 - 128/255), R = 128.
        let (drawn, [b, g, r, a]) = frame(&mut compose, (&game, false));
        assert!(drawn);
        assert!((126..=128).contains(&b) && g == 0 && (127..=129).contains(&r) && a == 255);
        // Nothing visible and no focus: the frame is the game's alone.
        assert!(host.write(2, 2, false, &[0; 16]));
        assert_eq!(
            frame(&mut compose, (&game, false)),
            (false, [255, 0, 0, 255])
        );
        // A page with the focus is drawn even when nothing on it shows.
        assert_eq!(frame(&mut compose, (&game, true)), (true, [255, 0, 0, 255]));
        // Ten pictures in a row (green and red in turn, opaque), each shown: the upload
        // buffers are made once and used in turn.
        for picture in 0..10u8 {
            let pixel = if picture % 2 == 0 {
                [0, 255, 0, 255]
            } else {
                [0, 0, 255, 255]
            };
            assert!(host.write(2, 2, true, &pixel.repeat(4)));
            assert_eq!(
                frame(&mut compose, (&game, false)),
                (true, pixel),
                "picture {picture}"
            );
        }
        assert!(compose.uploads.made <= UPLOADS as u32);
        assert_eq!(compose.uploads.buffers.len(), UPLOADS);
        // A new size makes a new texture.
        assert!(host.write(1, 1, true, &[0, 255, 0, 255]));
        let (drawn, pixel) = frame(&mut compose, (&game, false));
        assert!(drawn && pixel == [0, 255, 0, 255]);
        CloseHandle(event).unwrap();
    }
}
