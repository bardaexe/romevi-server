// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pins of what the game runtime hands the DLL (refactor stage S0): the input poll's and the
//! present call's structs, field by field, and the exports' signatures. The runtime lays these
//! out; a number here changes only with a new version of the contract on both sides.

use std::ffi::c_void;
use std::mem::{align_of, offset_of, size_of};

use romevi_client::attach::{
    romevi_attach_host_v1, romevi_input_v1, romevi_present_v1, romevi_present_world_v1,
    romevi_storage_context_v1,
};
use romevi_client::compose::Present;
use romevi_client::nui::{Input, KEYBOARD, POINTER};

#[test]
fn the_input_poll_keeps_its_layout() {
    assert_eq!(size_of::<Input>(), 56);
    assert_eq!(align_of::<Input>(), 8);
    assert_eq!(offset_of!(Input, size), 0);
    assert_eq!(offset_of!(Input, version), 4);
    assert_eq!(offset_of!(Input, keys), 8);
    assert_eq!(offset_of!(Input, count), 16);
    assert_eq!(offset_of!(Input, flags), 24);
    assert_eq!(offset_of!(Input, x), 28);
    assert_eq!(offset_of!(Input, y), 32);
    assert_eq!(offset_of!(Input, width), 36);
    assert_eq!(offset_of!(Input, height), 40);
    assert_eq!(offset_of!(Input, wheel), 44);
    assert_eq!(offset_of!(Input, dpi), 48);
    // The poll's answer.
    assert_eq!((KEYBOARD, POINTER), (1, 2));
}

#[test]
fn the_present_call_keeps_its_layout() {
    assert_eq!(size_of::<Present>(), 72);
    assert_eq!(align_of::<Present>(), 8);
    assert_eq!(offset_of!(Present, size), 0);
    assert_eq!(offset_of!(Present, version), 4);
    assert_eq!(offset_of!(Present, device), 8);
    assert_eq!(offset_of!(Present, list), 16);
    assert_eq!(offset_of!(Present, target), 24);
    assert_eq!(offset_of!(Present, format), 32);
    assert_eq!(offset_of!(Present, width), 36);
    assert_eq!(offset_of!(Present, height), 40);
    assert_eq!(offset_of!(Present, color), 44);
    assert_eq!(offset_of!(Present, paper_white), 48);
    assert_eq!(offset_of!(Present, keep), 56);
    assert_eq!(offset_of!(Present, keep_context), 64);
    // A field of another type does not compile.
    fn fields(present: &Present) {
        let _: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)> = present.keep;
        let _: f32 = present.paper_white;
    }
    let _ = fields;
}

#[test]
fn the_exports_keep_their_signatures() {
    // A signature that changed does not compile.
    let _: unsafe extern "C" fn(u32, *const u8, usize) -> i32 = romevi_storage_context_v1;
    let _: unsafe extern "C" fn(*const Input) -> u32 = romevi_input_v1;
    let _: unsafe extern "C" fn(*const Present) = romevi_present_v1;
    let _: unsafe extern "C" fn(*const Present) = romevi_present_world_v1;
    let _: unsafe extern "C" fn(*const romevi_abi::HostV1) -> i32 = romevi_attach_host_v1;
}
