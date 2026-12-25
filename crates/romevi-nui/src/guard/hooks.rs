// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The guard's stand-ins for Winsock's functions that connect or send to an address, and the
//! real functions they go on to. Each has the real one's signature (`winsock2.h`); the
//! addresses are kept as plain pointers (`*const c_void`), which is what the system passes.
//!
//! `connect`, `WSAConnect`, `sendto` and `WSASendTo` go on when the policy allows their address
//! ([`super::allows`]); the functions that look a name up and connect in one call
//! (`WSAConnectByNameW`, `WSAConnectByNameA`, `WSAConnectByList`) are refused outright: the
//! guard never sees where they go.
use std::{
    ffi::{CStr, c_void},
    sync::atomic::{AtomicUsize, Ordering},
};
use windows::Win32::{
    Foundation::FALSE,
    Networking::WinSock::{SOCKET_ERROR, WSAEACCES, WSASetLastError},
};
use windows::core::BOOL;

/// The most bytes of a `sockaddr` read: `SOCKADDR_STORAGE`'s size (`ws2def.h`).
const MAX_SOCKADDR: usize = 128;

/// A Winsock function the guard stands in for.
pub(super) struct Hook {
    /// Its name in `ws2_32.dll`.
    pub(super) name: &'static CStr,
    /// The real function's address (0: not looked up yet, or not there).
    pub(super) real: &'static AtomicUsize,
    /// The guard's stand-in.
    pub(super) stand_in: usize,
}

static REAL_CONNECT: AtomicUsize = AtomicUsize::new(0);
static REAL_WSA_CONNECT: AtomicUsize = AtomicUsize::new(0);
static REAL_SENDTO: AtomicUsize = AtomicUsize::new(0);
static REAL_WSA_SENDTO: AtomicUsize = AtomicUsize::new(0);
/// Never called: refused outright. Kept so its import slots are found and redirected.
static REAL_CONNECT_BY_NAME_W: AtomicUsize = AtomicUsize::new(0);
static REAL_CONNECT_BY_NAME_A: AtomicUsize = AtomicUsize::new(0);
static REAL_CONNECT_BY_LIST: AtomicUsize = AtomicUsize::new(0);

type Connect = unsafe extern "system" fn(usize, *const c_void, i32) -> i32;
type WsaConnect = unsafe extern "system" fn(
    usize,
    *const c_void,
    i32,
    *const c_void,
    *mut c_void,
    *const c_void,
    *const c_void,
) -> i32;
type SendTo = unsafe extern "system" fn(usize, *const u8, i32, i32, *const c_void, i32) -> i32;
type WsaSendTo = unsafe extern "system" fn(
    usize,
    *const c_void,
    u32,
    *mut u32,
    u32,
    *const c_void,
    i32,
    *mut c_void,
    *const c_void,
) -> i32;

type ConnectByNameW = unsafe extern "system" fn(
    usize,
    *const u16,
    *const u16,
    *mut u32,
    *mut c_void,
    *mut u32,
    *mut c_void,
    *const c_void,
    *const c_void,
) -> BOOL;
type ConnectByNameA = unsafe extern "system" fn(
    usize,
    *const u8,
    *const u8,
    *mut u32,
    *mut c_void,
    *mut u32,
    *mut c_void,
    *const c_void,
    *const c_void,
) -> BOOL;
type ConnectByList = unsafe extern "system" fn(
    usize,
    *const c_void,
    *mut u32,
    *mut c_void,
    *mut u32,
    *mut c_void,
    *const c_void,
    *const c_void,
) -> BOOL;

/// Every function the guard stands in for.
pub(super) fn hooks() -> [Hook; 7] {
    [
        hook(c"connect", &REAL_CONNECT, connect as Connect as usize),
        hook(
            c"WSAConnect",
            &REAL_WSA_CONNECT,
            wsa_connect as WsaConnect as usize,
        ),
        hook(c"sendto", &REAL_SENDTO, sendto as SendTo as usize),
        hook(
            c"WSASendTo",
            &REAL_WSA_SENDTO,
            wsa_send_to as WsaSendTo as usize,
        ),
        hook(
            c"WSAConnectByNameW",
            &REAL_CONNECT_BY_NAME_W,
            connect_by_name_w as ConnectByNameW as usize,
        ),
        hook(
            c"WSAConnectByNameA",
            &REAL_CONNECT_BY_NAME_A,
            connect_by_name_a as ConnectByNameA as usize,
        ),
        hook(
            c"WSAConnectByList",
            &REAL_CONNECT_BY_LIST,
            connect_by_list as ConnectByList as usize,
        ),
    ]
}

fn hook(name: &'static CStr, real: &'static AtomicUsize, stand_in: usize) -> Hook {
    Hook {
        name,
        real,
        stand_in,
    }
}

/// Whether the socket may go to the `length` bytes at `address`. None given: no.
fn allowed(address: *const c_void, length: i32) -> bool {
    let Ok(length) = usize::try_from(length) else {
        return false;
    };
    if address.is_null() || length == 0 {
        return false;
    }
    // SAFETY: the caller gave Winsock `length` readable bytes at `address`; no more than a
    // `SOCKADDR_STORAGE` is read.
    let bytes =
        unsafe { std::slice::from_raw_parts(address.cast::<u8>(), length.min(MAX_SOCKADDR)) };
    super::allows(bytes)
}

/// Refuse the call: counted, "permission denied" for the caller, and `failure` returned.
fn refuse<T>(failure: T) -> T {
    super::count_refusal();
    // SAFETY: sets this thread's Winsock error, nothing else.
    unsafe { WSASetLastError(WSAEACCES.0) };
    failure
}

/// The real function behind `real`, if it was looked up.
fn real<F: Copy>(real: &AtomicUsize) -> Option<F> {
    let address = real.load(Ordering::Acquire);
    // SAFETY: `real` holds 0 or the address `GetProcAddress` gave for the function whose
    // signature `F` is (each static is read only with its own type).
    (address != 0).then(|| unsafe { std::mem::transmute_copy::<usize, F>(&address) })
}

unsafe extern "system" fn connect(socket: usize, address: *const c_void, length: i32) -> i32 {
    match real::<Connect>(&REAL_CONNECT) {
        // SAFETY: the real function, with the caller's own arguments.
        Some(go_on) if allowed(address, length) => unsafe { go_on(socket, address, length) },
        _ => refuse(SOCKET_ERROR),
    }
}

unsafe extern "system" fn wsa_connect(
    socket: usize,
    address: *const c_void,
    length: i32,
    caller_data: *const c_void,
    callee_data: *mut c_void,
    quality: *const c_void,
    group_quality: *const c_void,
) -> i32 {
    match real::<WsaConnect>(&REAL_WSA_CONNECT) {
        // SAFETY: the real function, with the caller's own arguments.
        Some(go_on) if allowed(address, length) => unsafe {
            go_on(
                socket,
                address,
                length,
                caller_data,
                callee_data,
                quality,
                group_quality,
            )
        },
        _ => refuse(SOCKET_ERROR),
    }
}

/// No address: the socket's own (connected, so checked when it connected).
unsafe extern "system" fn sendto(
    socket: usize,
    buffer: *const u8,
    length: i32,
    flags: i32,
    address: *const c_void,
    address_length: i32,
) -> i32 {
    match real::<SendTo>(&REAL_SENDTO) {
        // SAFETY: the real function, with the caller's own arguments.
        Some(go_on) if address.is_null() || allowed(address, address_length) => unsafe {
            go_on(socket, buffer, length, flags, address, address_length)
        },
        _ => refuse(SOCKET_ERROR),
    }
}

/// No address: the socket's own (connected, so checked when it connected).
#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn wsa_send_to(
    socket: usize,
    buffers: *const c_void,
    count: u32,
    sent: *mut u32,
    flags: u32,
    address: *const c_void,
    address_length: i32,
    overlapped: *mut c_void,
    completion: *const c_void,
) -> i32 {
    match real::<WsaSendTo>(&REAL_WSA_SENDTO) {
        // SAFETY: the real function, with the caller's own arguments.
        Some(go_on) if address.is_null() || allowed(address, address_length) => unsafe {
            go_on(
                socket,
                buffers,
                count,
                sent,
                flags,
                address,
                address_length,
                overlapped,
                completion,
            )
        },
        _ => refuse(SOCKET_ERROR),
    }
}

/// `WSAConnectByNameW`: refused.
#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn connect_by_name_w(
    _socket: usize,
    _name: *const u16,
    _service: *const u16,
    _local_length: *mut u32,
    _local: *mut c_void,
    _remote_length: *mut u32,
    _remote: *mut c_void,
    _timeout: *const c_void,
    _reserved: *const c_void,
) -> BOOL {
    refuse(FALSE)
}

/// `WSAConnectByNameA`: refused.
#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn connect_by_name_a(
    _socket: usize,
    _name: *const u8,
    _service: *const u8,
    _local_length: *mut u32,
    _local: *mut c_void,
    _remote_length: *mut u32,
    _remote: *mut c_void,
    _timeout: *const c_void,
    _reserved: *const c_void,
) -> BOOL {
    refuse(FALSE)
}

/// `WSAConnectByList`: refused.
#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn connect_by_list(
    _socket: usize,
    _addresses: *const c_void,
    _local_length: *mut u32,
    _local: *mut c_void,
    _remote_length: *mut u32,
    _remote: *mut c_void,
    _timeout: *const c_void,
    _reserved: *const c_void,
) -> BOOL {
    refuse(FALSE)
}
