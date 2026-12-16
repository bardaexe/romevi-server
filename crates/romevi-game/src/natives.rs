// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's script natives: the functions its scripts call. The framework calls their handlers
//! directly, with the same call context the game's script VM passes, and only from the game's
//! script thread (see `owner`).

use crate::image::Image;

/// One native: the 64-bit id its handler embeds, and where the handler is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Native {
    pub id: u64,
    pub offset: u64,
}

/// What a handler receives: argument slots, result slots and how many arguments there are.
#[repr(C)]
struct Context {
    args: *mut u64,
    results: *mut u64,
    argc: u32,
    result_slots: u32,
}

/// Argument slots a call may use; the game's own calls never pass more.
pub const MAX_ARGS: usize = 24;
pub const RESULT_SLOTS: usize = 4;

/// Start a new instance of a script by name hash: `(hash, 0, stack size)` -> thread id.
pub const START_SCRIPT: usize = 93;
/// Set the current script thread's priority: `(priority)`.
pub const SET_THREAD_PRIORITY: usize = 94;
/// End a script thread: `(thread id)`.
pub const TERMINATE_THREAD: usize = 95;

/// The natives ROME VI uses, in the previous framework's order (indices are referred to by the
/// features). `docs/natives.md` lists what each one is used for.
pub const CATALOG: [Native; 105] = [
    Native {
        id: 0xD1F0E9882BD42914,
        offset: 0x3C07510,
    }, // 0
    Native {
        id: 0x6C660BB25792A0F9,
        offset: 0x3C09D00,
    }, // 1
    Native {
        id: 0x91D0AAF83DCF226A,
        offset: 0x3C09ED0,
    }, // 2
    Native {
        id: 0x53E25C7ADC65CCAE,
        offset: 0x3C136D0,
    }, // 3
    Native {
        id: 0xBA3B9AE430D463F9,
        offset: 0x3C13B80,
    }, // 4
    Native {
        id: 0x3BD903475A3C78C9,
        offset: 0x3C14370,
    }, // 5
    Native {
        id: 0xF7D1A79123E63D77,
        offset: 0x3C12F00,
    }, // 6
    Native {
        id: 0x9268240B607556B2,
        offset: 0x4BD5CB0,
    }, // 7
    Native {
        id: 0xF043FD1068E2C789,
        offset: 0x4BD95E0,
    }, // 8
    Native {
        id: 0xA95AB1D54ED7C88F,
        offset: 0x4BD83B0,
    }, // 9
    Native {
        id: 0xB0E190742894A84B,
        offset: 0x44C5BE0,
    }, // 10
    Native {
        id: 0xD464F8E521B3E7B4,
        offset: 0x44C09C0,
    }, // 11
    Native {
        id: 0xE890D75D3AD79003,
        offset: 0x44C1430,
    }, // 12
    Native {
        id: 0xD3F03E97A81BA832,
        offset: 0x44C14B0,
    }, // 13
    Native {
        id: 0xFF5F4068312543A6,
        offset: 0x4BD0EA0,
    }, // 14
    Native {
        id: 0x0E3B205C046D5EFD,
        offset: 0x4BD0500,
    }, // 15
    Native {
        id: 0xED6A4B3D621CD89C,
        offset: 0x4BD1AB0,
    }, // 16
    Native {
        id: 0xA7E3A4AAB81B1688,
        offset: 0x4BD1410,
    }, // 17
    Native {
        id: 0x18AFB44582A4E077,
        offset: 0x3C0DDB0,
    }, // 18
    Native {
        id: 0xFB1F984EF51BF79E,
        offset: 0x44C6EF0,
    }, // 19
    Native {
        id: 0x6DEF2C9A2589560C,
        offset: 0x3C0A460,
    }, // 20
    Native {
        id: 0x3CD34B701F635079,
        offset: 0x3C0A7B0,
    }, // 21
    Native {
        id: 0x95BE623A0D24F67E,
        offset: 0x3C0A880,
    }, // 22
    Native {
        id: 0x0121BBE16337CEB2,
        offset: 0x3C14D00,
    }, // 23
    Native {
        id: 0x91692E90E3664484,
        offset: 0x3C14F10,
    }, // 24
    Native {
        id: 0xE5D157829F6B52FE,
        offset: 0x4BF5050,
    }, // 25
    Native {
        id: 0xE2DA35F466854298,
        offset: 0x4BF5E90,
    }, // 26
    Native {
        id: 0x8F49AC9944BF22DD,
        offset: 0x4A85110,
    }, // 27
    Native {
        id: 0x61E3F9C208A4F29D,
        offset: 0x4BF8EA0,
    }, // 28
    Native {
        id: 0x3465D18749B305EB,
        offset: 0x4A93160,
    }, // 29
    Native {
        id: 0x9DB903CF05D701C5,
        offset: 0x4461060,
    }, // 30
    Native {
        id: 0x622A2E49ED7C4747,
        offset: 0x44695E0,
    }, // 31
    Native {
        id: 0xD742B065B5269106,
        offset: 0x4460770,
    }, // 32
    Native {
        id: 0xF848F103C6D37271,
        offset: 0x445F9B0,
    }, // 33
    Native {
        id: 0xEA19D1F9563AA0E3,
        offset: 0x4A84370,
    }, // 34
    Native {
        id: 0x834CDF67555CB075,
        offset: 0x44BD5C0,
    }, // 35
    Native {
        id: 0xF6740262543ACD06,
        offset: 0x3E885A0,
    }, // 36
    Native {
        id: 0x465FE2ABC5781BB4,
        offset: 0x4A82950,
    }, // 37
    Native {
        id: 0x32F80E5ECB9E97D7,
        offset: 0x4BD1930,
    }, // 38
    Native {
        id: 0x26A8372BB81C7A4F,
        offset: 0x4501320,
    }, // 39
    Native {
        id: 0xB41E31626C906982,
        offset: 0x4503140,
    }, // 40
    Native {
        id: 0x158C3F087DC97878,
        offset: 0x3C09F50,
    }, // 41
    Native {
        id: 0x742054EA53D89812,
        offset: 0x3C13BE0,
    }, // 42
    Native {
        id: 0xF467A691A6ACDFDF,
        offset: 0x3CD1E40,
    }, // 43
    Native {
        id: 0xA7D6A859FDAD2D4A,
        offset: 0x3CD1FC0,
    }, // 44
    Native {
        id: 0x770BD74372134FD0,
        offset: 0x4A881D0,
    }, // 45
    Native {
        id: 0xAB6883F352096D4D,
        offset: 0x4A8ECA0,
    }, // 46
    Native {
        id: 0xC7A4753FEECEA54C,
        offset: 0x44C5F80,
    }, // 47
    Native {
        id: 0xF485D0741C588BD1,
        offset: 0x3E843B0,
    }, // 48
    Native {
        id: 0x3374F13934AF2850,
        offset: 0x3C0C570,
    }, // 49
    Native {
        id: 0x9959D871B7A60E03,
        offset: 0x3CD46A0,
    }, // 50
    Native {
        id: 0x73934974EDACB3CB,
        offset: 0x4BCFB50,
    }, // 51
    Native {
        id: 0xEEBC537984918413,
        offset: 0x3C0D1A0,
    }, // 52
    Native {
        id: 0xD2AD278166CB163B,
        offset: 0x3C0D050,
    }, // 53
    Native {
        id: 0xB23102F044E65382,
        offset: 0x3C063A0,
    }, // 54
    Native {
        id: 0x92E8F3C3EA28A89F,
        offset: 0x3C0A3E0,
    }, // 55
    Native {
        id: 0x29C0E72B968EA831,
        offset: 0x4BD88B0,
    }, // 56
    Native {
        id: 0x88C97E5E37D82C5F,
        offset: 0x3E91DB0,
    }, // 57
    Native {
        id: 0x6D738559B1B46693,
        offset: 0x3E83400,
    }, // 58
    Native {
        id: 0x11DC91E6D75B42D3,
        offset: 0x3E90B70,
    }, // 59
    Native {
        id: 0x1D4867B52FB3052E,
        offset: 0x3E86760,
    }, // 60
    Native {
        id: 0xD6A6DBC9C781CF9A,
        offset: 0x4BC66A0,
    }, // 61
    Native {
        id: 0xC8A5C85240DA1476,
        offset: 0x4BDB410,
    }, // 62
    Native {
        id: 0x7D62226D37F58B53,
        offset: 0x4BDA5D0,
    }, // 63
    Native {
        id: 0x9D26A0FB82422FB7,
        offset: 0x4BCD6A0,
    }, // 64
    Native {
        id: 0x6A33BF09560E28AE,
        offset: 0x4A93910,
    }, // 65
    Native {
        id: 0x29BE432D90B37A53,
        offset: 0x4BCE880,
    }, // 66
    Native {
        id: 0x355B131B1FAD3E4E,
        offset: 0x4A8A720,
    }, // 67
    Native {
        id: 0x27C85A0306D96E51,
        offset: 0x4BF4FC0,
    }, // 68
    Native {
        id: 0x04D21127C5AD3A60,
        offset: 0x3CD69A0,
    }, // 69
    Native {
        id: 0x6D40C881B2E5A6F3,
        offset: 0x3CD53C0,
    }, // 70
    Native {
        id: 0x5E2192A205C1C357,
        offset: 0x3E92010,
    }, // 71
    Native {
        id: 0x030EFF3E882056A7,
        offset: 0x3E85700,
    }, // 72
    Native {
        id: 0xD8B095E444631F88,
        offset: 0x44CA780,
    }, // 73
    Native {
        id: 0x20E10293D13ADD21,
        offset: 0x4BD8960,
    }, // 74
    Native {
        id: 0x5E3FC76785AA9EBC,
        offset: 0x4BDB5E0,
    }, // 75
    Native {
        id: 0x292E82253C0F6216,
        offset: 0x44604E0,
    }, // 76
    Native {
        id: 0x895CEAF912BFC7FF,
        offset: 0x44FCDC0,
    }, // 77
    Native {
        id: 0x0430B50DC8065BD9,
        offset: 0x3CD48C0,
    }, // 78
    Native {
        id: 0x6F9A64F38E2B40A7,
        offset: 0x3CCE040,
    }, // 79
    Native {
        id: 0x93551A734004CA67,
        offset: 0x4503310,
    }, // 80
    Native {
        id: 0xD21824F5CAB09D98,
        offset: 0x4460540,
    }, // 81
    Native {
        id: 0x62CC82FFB7FEBD6A,
        offset: 0x44C9430,
    }, // 82
    Native {
        id: 0x03D84ECC9F9C8B14,
        offset: 0x4A92990,
    }, // 83
    Native {
        id: 0x6F1E15F3E06E2BBB,
        offset: 0x4A90FD0,
    }, // 84
    Native {
        id: 0xC729E2B501205689,
        offset: 0x4A908C0,
    }, // 85
    Native {
        id: 0x09692FFDAAB262AC,
        offset: 0x44BBFE0,
    }, // 86
    Native {
        id: 0xBF7F4C4E327D05E8,
        offset: 0x44BDB20,
    }, // 87
    Native {
        id: 0xB8555AB50D3C3625,
        offset: 0x44C2080,
    }, // 88
    Native {
        id: 0x84D05DA82C78BBE9,
        offset: 0x44BCE30,
    }, // 89
    Native {
        id: 0xAD6886E212DF34E0,
        offset: 0x445FE00,
    }, // 90
    Native {
        id: 0x13D4BE90ACAD1FDA,
        offset: 0x3CD2F10,
    }, // 91
    Native {
        id: 0x8B7745B99260A055,
        offset: 0x4BD10A0,
    }, // 92
    Native {
        id: 0x5ACCC56D14E3983C,
        offset: 0x3DDF420,
    }, // 93
    Native {
        id: 0x0D120D5EBD49A211,
        offset: 0x3DDF2C0,
    }, // 94
    Native {
        id: 0xBF15E5AD7812AD51,
        offset: 0x4468B10,
    }, // 95
    Native {
        id: 0xDA47D31E9BE29968,
        offset: 0x4500980,
    }, // 96
    Native {
        id: 0x2DFE46C8D8A0DAA1,
        offset: 0x45013E0,
    }, // 97
    Native {
        id: 0x37B27ED0E86B4B03,
        offset: 0x3C14F80,
    }, // 98
    Native {
        id: 0x34DBCCABDC3002B3,
        offset: 0x445DBE0,
    }, // 99
    Native {
        id: 0x9D5FCC36F5C8DF0E,
        offset: 0x4469E80,
    }, // 100
    Native {
        id: 0xAD4630A3414E9FF6,
        offset: 0x3C0CE60,
    }, // 101
    Native {
        id: 0x294E68AB82610485,
        offset: 0x3C08A00,
    }, // 102
    Native {
        id: 0x1B6C104179335083,
        offset: 0x445C750,
    }, // 103
    Native {
        id: 0x99BABF1DDA091077,
        offset: 0x446A220,
    }, // 104
];

/// `mov rcx, imm64`'s opcode, and `mov [rax], rcx`: a handler's id is the immediate between them.
const MOV_RCX_IMM64: [u8; 2] = [0x48, 0xB9];
const MOV_RAX_POINTEE_RCX: [u8; 3] = [0x48, 0x89, 0x08];
/// Those two instructions with the 8-byte id.
const IDENTITY_BYTES: usize = 13;
/// The bytes of a handler searched for its id: its first kilobyte.
const HANDLER_BYTES: usize = 1024;
/// The alignment the game's native call wants of the argument and result cells.
const CELL_ALIGNMENT: usize = 16;

/// How a handler identifies itself: `mov rcx, <id>; mov [rax], rcx` within its first kilobyte.
pub fn identifies(code: &[u8], id: u64) -> bool {
    let mut pattern = [0u8; IDENTITY_BYTES];
    pattern[..2].copy_from_slice(&MOV_RCX_IMM64);
    pattern[2..10].copy_from_slice(&id.to_le_bytes());
    pattern[10..].copy_from_slice(&MOV_RAX_POINTEE_RCX);
    code.windows(pattern.len()).any(|window| window == pattern)
}

/// A bit per catalogue entry: which natives are present in this build as expected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Verified(u128);

impl Verified {
    /// Check every handler in the running game.
    pub fn check(image: &Image) -> Self {
        let mut verified = 0u128;
        let mut code = vec![0u8; HANDLER_BYTES];
        for (index, native) in CATALOG.iter().enumerate() {
            if image.read_into(image.at(native.offset), &mut code) && identifies(&code, native.id) {
                verified |= 1 << index;
            }
        }
        Self(verified)
    }

    pub fn has(self, index: usize) -> bool {
        index < CATALOG.len() && self.0 & (1 << index) != 0
    }

    /// Whether every listed native is present.
    pub fn all(self, indices: &[usize]) -> bool {
        indices.iter().all(|&index| self.has(index))
    }

    /// The natives that are missing, for the log.
    pub fn missing(self) -> Vec<usize> {
        (0..CATALOG.len())
            .filter(|&index| !self.has(index))
            .collect()
    }
}

/// Call native `index` with `args` (each a 64-bit slot: integers, handles, pointers, or an f32 in
/// the low half) and return its result slots.
///
/// # Safety
/// Only on the game's script thread, inside the framework's script scope, after [`Verified`]
/// confirmed this native, and with the argument count and kinds this native expects.
pub unsafe fn call(image: &Image, index: usize, args: &[u64]) -> [u64; RESULT_SLOTS] {
    let native = CATALOG[index];
    let mut slots = [0u64; MAX_ARGS];
    slots[..args.len()].copy_from_slice(args);
    let mut results = [0u64; RESULT_SLOTS];
    let mut context = Context {
        args: slots.as_mut_ptr(),
        results: results.as_mut_ptr(),
        argc: args.len() as u32,
        result_slots: RESULT_SLOTS as u32,
    };
    // SAFETY: the caller guarantees the script context; the handler reads `argc` slots and writes
    // at most `result_slots`, both of which live on this stack frame for the call.
    unsafe {
        let handler: unsafe extern "C" fn(*mut Context) =
            std::mem::transmute(image.at(native.offset) as usize);
        handler(&mut context);
    }
    results
}

/// Result cells a call by handler has room for: more than any native of this build fills.
pub const RESULT_CELLS: usize = 16;

/// Why [`invoke`] did not return a native's results.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    /// The handler at that offset is not the native's: another game build.
    #[error("this game build has no such native")]
    Absent,
    /// The native faulted (a wrong argument, most often). Every native holds the game's native
    /// lock while it runs ([`crate::lock`]), and one stopped half-way may never let it go: no
    /// native, the game's own included, could run again. Only returned when no [`on_fault`]
    /// handler is set; that handler ends the game first.
    #[error("the native failed in the game with {0}, so the game cannot go on")]
    Faulted(crate::guard::Fault, crate::lock::Held),
}

/// What runs when a call into the game faults while it may hold the game's native lock: given
/// the native's id (none for one of the framework's own calls into the game), the fault and
/// whether the lock was left held as far as it can be read, it ends the game.
pub type OnFault = fn(Option<u64>, crate::guard::Fault, crate::lock::Held) -> !;

static ON_FAULT: std::sync::OnceLock<OnFault> = std::sync::OnceLock::new();

/// Set what ends the game when a native faults. Once.
pub fn on_fault(handler: OnFault) {
    let _ = ON_FAULT.set(handler);
}

/// A guarded call into the game that takes the game's native lock (a native, or the framework's
/// own call under it) failed with `fault`; `before` is the lock before it. The handler set by
/// [`on_fault`] ends the game, whatever the lock reads: a fault inside a native is never gone on
/// from, since the lock may be held (and if it reads let go, what the native did is half done).
/// Without a handler the fault is [`Refused::Faulted`].
pub fn fault_checked(
    image: &Image,
    id: Option<u64>,
    before: Option<crate::lock::State>,
    fault: crate::guard::Fault,
) -> Refused {
    let held = crate::lock::after_fault(image, before);
    if let Some(handler) = ON_FAULT.get() {
        handler(id, fault, held);
    }
    Refused::Faulted(fault, held)
}

/// Call the native whose handler is at `offset`, if it is the one registered as `id`, with the
/// first `count` of `args` laid out as the game's script VM lays them out (an entity and a
/// vector two cells each); its results land in `results`. The call is guarded
/// ([`crate::guard`]): a native that faults ends the game ([`fault_checked`]), since it may have
/// left the game's native lock held.
///
/// This is how the natives outside [`CATALOG`] are called: the whole table of the supported
/// build (`romevi_session::natives`) names each by id and handler. The cells are the call's
/// own memory (`romevi_session::natives::Call::buffers`), not this function's: the handler
/// reads and writes nothing ROME VI did not set aside for this one call.
///
/// # Safety
/// Only on the game's script thread, inside the framework's script scope, with the cells this
/// native expects; `args` and `results` are aligned to 16 bytes, and every pointer among the
/// cells points to memory that lives through the call and is large enough for what the native
/// reads or writes there.
pub unsafe fn invoke(
    image: &Image,
    id: u64,
    offset: u64,
    args: &mut [u64; MAX_CALL_ARGS],
    count: usize,
    results: &mut [u64; RESULT_CELLS],
) -> Result<(), Refused> {
    if offset >= crate::image::MIN_IMAGE_SIZE {
        return Err(Refused::Absent);
    }
    let mut code = [0u8; HANDLER_BYTES];
    if !image.read_into(image.at(offset), &mut code) || !identifies(&code, id) {
        return Err(Refused::Absent);
    }
    if count > MAX_CALL_ARGS {
        return Err(Refused::Absent);
    }
    debug_assert!(
        (args.as_ptr() as usize).is_multiple_of(CELL_ALIGNMENT)
            && (results.as_ptr() as usize).is_multiple_of(CELL_ALIGNMENT)
    );
    let mut context = Context {
        args: args.as_mut_ptr(),
        results: results.as_mut_ptr(),
        argc: count as u32,
        result_slots: RESULT_CELLS as u32,
    };
    // SAFETY: the handler is this native's (its id is in its code); the caller guarantees
    // the script context and the cells. It reads `argc` cells and writes its result cells,
    // both the caller's for the call; the context lives on this stack frame. A handler takes
    // one pointer.
    let before = crate::lock::state(image);
    unsafe {
        let handler: unsafe extern "C" fn(*mut std::ffi::c_void) =
            std::mem::transmute(image.at(offset) as usize);
        crate::guard::call(handler, (&raw mut context).cast())
            .map_err(|fault| fault_checked(image, Some(id), before, fault))?;
    }
    Ok(())
}

/// Cells on a 16-byte boundary, as [`invoke`] takes them.
#[repr(C, align(16))]
struct Aligned<const N: usize>([u64; N]);

/// [`invoke`] for the framework's own fixed calls, whose cells it lays out itself (the async
/// creation natives, `DELETE_ENTITY`): `cells` are copied into aligned cells for the call, and
/// the results come back.
///
/// # Safety
/// As [`invoke`]; every cell that is an address must point at memory of the caller's that
/// lives through the call and is large enough for what the native reads or writes there.
pub unsafe fn invoke_cells(
    image: &Image,
    id: u64,
    offset: u64,
    cells: &[u64],
) -> Result<[u64; RESULT_CELLS], Refused> {
    if cells.len() > MAX_CALL_ARGS {
        return Err(Refused::Absent);
    }
    let mut args = Aligned([0u64; MAX_CALL_ARGS]);
    args.0[..cells.len()].copy_from_slice(cells);
    let mut results = Aligned([0u64; RESULT_CELLS]);
    // SAFETY: the caller's promise; both arrays are aligned and live through the call.
    unsafe { invoke(image, id, offset, &mut args.0, cells.len(), &mut results.0) }?;
    Ok(results.0)
}

/// Argument cells a call by handler may fill: more than any native of this build takes
/// (`romevi_session::natives::CALL_CELLS`, which a test holds equal).
pub const MAX_CALL_ARGS: usize = 64;

/// An f32 argument.
pub fn float(value: f32) -> u64 {
    u64::from(value.to_bits())
}

/// An f32 result.
pub fn as_float(slot: u64) -> f32 {
    f32::from_bits(slot as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handler_is_recognized_by_its_embedded_id_only() {
        let id = 0xD1F0_E988_2BD4_2914u64;
        let mut code = vec![0x90u8; 64];
        code[20..22].copy_from_slice(&[0x48, 0xB9]);
        code[22..30].copy_from_slice(&id.to_le_bytes());
        code[30..33].copy_from_slice(&[0x48, 0x89, 0x08]);
        assert!(identifies(&code, id));
        assert!(!identifies(&code, id ^ 1));
        code[32] = 0x09;
        assert!(!identifies(&code, id));
    }

    #[test]
    fn the_catalogue_has_distinct_natives_inside_the_image() {
        for (i, a) in CATALOG.iter().enumerate() {
            assert!(a.offset < crate::image::MIN_IMAGE_SIZE);
            for b in &CATALOG[i + 1..] {
                assert_ne!(a.offset, b.offset);
                assert_ne!(a.id, b.id);
            }
        }
    }

    #[test]
    fn floats_travel_in_the_low_half_of_a_slot() {
        assert_eq!(as_float(float(1.5)), 1.5);
        assert_eq!(float(1.0) >> 32, 0);
    }

    #[test]
    fn verified_bits_report_missing_natives() {
        let verified = Verified(0b101);
        assert!(verified.has(0) && !verified.has(1) && verified.has(2));
        assert!(verified.all(&[0, 2]) && !verified.all(&[0, 1]));
        assert_eq!(verified.missing().len(), CATALOG.len() - 2);
    }
}
