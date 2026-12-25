// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The connection guard in a real process (its own test program: the guard is process-wide).
//! Before it starts, a connection to this PC goes through; once it is live it is refused, with
//! "permission denied", under either policy, and each refusal is counted. Windows only.
#![cfg(windows)]

use romevi_nui::guard::{self, Policy};
use std::{
    io::ErrorKind,
    net::{TcpListener, TcpStream},
};

#[test]
fn connections_to_this_pc_are_refused_once_the_guard_is_live() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    TcpStream::connect(address).expect("before the guard, this PC is reached");

    assert!(guard::start(), "the guard's self-test passes");
    assert!(guard::live());
    for policy in [Policy::Public, Policy::Nothing] {
        guard::set_policy(policy);
        let before = guard::refused();
        let error = TcpStream::connect(address).expect_err("the guard refuses this PC");
        assert_eq!(error.kind(), ErrorKind::PermissionDenied, "{policy:?}");
        assert!(
            guard::refused() > before,
            "{policy:?}: the refusal is counted"
        );
    }
}
