// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! Pins of the runtime's contract (refactor stage S0): the size, alignment and every field's
//! offset of what crosses into the game runtime, as the runtime lays it out. A number here
//! changes only with a new version of the contract on both sides.

use std::mem::{align_of, offset_of, size_of};

use romevi_abi::{Before, Frame, HOST_VERSION, HostV1, Regs, UiInput, result};

#[test]
fn the_host_table_keeps_its_layout() {
    assert_eq!(HOST_VERSION, 1);
    assert_eq!(size_of::<HostV1>(), 96);
    assert_eq!(align_of::<HostV1>(), 8);
    assert_eq!(offset_of!(HostV1, version), 0);
    assert_eq!(offset_of!(HostV1, size), 4);
    assert_eq!(offset_of!(HostV1, image_base), 8);
    assert_eq!(offset_of!(HostV1, image_size), 16);
    assert_eq!(offset_of!(HostV1, image_blake3), 24);
    assert_eq!(offset_of!(HostV1, read), 56);
    assert_eq!(offset_of!(HostV1, hook), 64);
    assert_eq!(offset_of!(HostV1, redirect), 72);
    assert_eq!(offset_of!(HostV1, replace), 80);
    assert_eq!(offset_of!(HostV1, native_ui), 88);
}

#[test]
fn the_host_table_s_functions_keep_their_signatures() {
    // A field of another type does not compile.
    fn fields(host: &HostV1) {
        let _: unsafe extern "C" fn(u64, *const u8, usize) -> u32 = host.read;
        let _: unsafe extern "C" fn(u64, *const u8, usize, Before) -> i32 = host.hook;
        let _: unsafe extern "C" fn(u64, u64, Before) -> i32 = host.redirect;
        let _: unsafe extern "C" fn(u64, u64, u64) -> i32 = host.replace;
        let _: extern "C" fn() -> u32 = host.native_ui;
        let _: [u8; 32] = host.image_blake3;
    }
    let _ = fields;
    let _: Option<unsafe extern "C" fn(*mut Regs)> = None::<Before>;
    assert_eq!(size_of::<Before>(), 8);
}

#[test]
fn the_registers_keep_their_order() {
    assert_eq!(size_of::<Regs>(), 72);
    assert_eq!(align_of::<Regs>(), 8);
    assert_eq!(offset_of!(Regs, r11), 0);
    assert_eq!(offset_of!(Regs, r10), 8);
    assert_eq!(offset_of!(Regs, r9), 16);
    assert_eq!(offset_of!(Regs, r8), 24);
    assert_eq!(offset_of!(Regs, rdx), 32);
    assert_eq!(offset_of!(Regs, rcx), 40);
    assert_eq!(offset_of!(Regs, rax), 48);
    assert_eq!(offset_of!(Regs, flags), 56);
    assert_eq!(offset_of!(Regs, ret), 64);
}

#[test]
fn the_ui_callback_s_structs_keep_their_layout() {
    assert_eq!(size_of::<UiInput>(), 56);
    assert_eq!(align_of::<UiInput>(), 8);
    assert_eq!(offset_of!(UiInput, size), 0);
    assert_eq!(offset_of!(UiInput, version), 4);
    assert_eq!(offset_of!(UiInput, keys), 8);
    assert_eq!(offset_of!(UiInput, count), 16);
    assert_eq!(offset_of!(UiInput, pads), 24);
    assert_eq!(offset_of!(UiInput, flags), 28);
    assert_eq!(offset_of!(UiInput, x), 32);
    assert_eq!(offset_of!(UiInput, y), 36);
    assert_eq!(offset_of!(UiInput, width), 40);
    assert_eq!(offset_of!(UiInput, height), 44);
    assert_eq!(offset_of!(UiInput, dpi), 48);
    assert_eq!(offset_of!(UiInput, wheel), 52);

    assert_eq!(size_of::<Frame>(), 16);
    assert_eq!(align_of::<Frame>(), 4);
    assert_eq!(offset_of!(Frame, width), 0);
    assert_eq!(offset_of!(Frame, height), 4);
    assert_eq!(offset_of!(Frame, kind), 8);
    assert_eq!(offset_of!(Frame, reserved), 12);

    assert_eq!(
        [
            result::CAPTURE,
            result::HIDDEN,
            result::KEEP,
            result::KEEP_CAPTURE,
            result::RELEASE,
            result::KEEP_PASSIVE
        ],
        [0, -1, -2, -3, -4, -5]
    );
}
