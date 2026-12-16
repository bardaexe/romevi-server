// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pins of the runtime module's contract, the module's side (refactor stage S0): its exports'
//! and the native bridge's signatures, and the JSON of its replies
//! (`docs/design/refactor/pins/script-replies.txt`). Every request the host's pinned file
//! (`script-requests.txt`, written by `romevi-script-loader`) holds must read here, so the two
//! sides are held to the same bytes. When a change is meant, write the file again and commit
//! it with the change:
//!
//! ```text
//! ROMEVI_PIN_WRITE=1 cargo test -p romevi-script-plugin bridge_pins
//! ```

use super::*;
use romevi_session::packet::{Page, ToServer};

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/design/refactor/pins/script-replies.txt"
);
const REQUESTS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/design/refactor/pins/script-requests.txt"
);
const WRITE: &str = "ROMEVI_PIN_WRITE=1 cargo test -p romevi-script-plugin bridge_pins";

/// Compare with the golden file, or write it when `ROMEVI_PIN_WRITE=1`.
fn golden(path: &str, write: &str, actual: &str) {
    if std::env::var("ROMEVI_PIN_WRITE").as_deref() == Ok("1") {
        std::fs::write(path, actual).unwrap_or_else(|e| panic!("writing {path}: {e}"));
        return;
    }
    let expected = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("reading {path}: {e}; write it with `{write}`"))
        .replace("\r\n", "\n");
    if expected == actual {
        return;
    }
    let (mut want, mut got) = (expected.lines(), actual.lines());
    for number in 1.. {
        let (a, b) = (want.next(), got.next());
        if a != b {
            panic!(
                "{path} differs at line {number}:\n  pinned: {a:?}\n  now:    {b:?}\n\
                 If the change is meant, run `{write}` and commit the file with the change."
            );
        }
    }
}

#[test]
fn the_exports_keep_their_signatures() {
    assert_eq!(ABI_VERSION, 4);
    // A signature that changed does not compile.
    let _: extern "C" fn() -> u32 = romevi_script_abi_version;
    let _: extern "C" fn(Option<NativeBridge>) -> u64 = romevi_script_create;
    let _: unsafe extern "C" fn(u64, *const u8, usize) -> i32 = romevi_script_request;
    let _: unsafe extern "C" fn(u64, *mut u8, usize) -> usize = romevi_script_read;
    let _: extern "C" fn(u64) = romevi_script_destroy;
    fn bridge(bridge: NativeBridge) {
        let _: unsafe extern "C" fn(u32, u64, *const u8, usize, *mut u8, usize) -> isize = bridge;
    }
    let _ = bridge;
    assert_eq!(std::mem::size_of::<Option<NativeBridge>>(), 8);
}

#[test]
fn the_replies_are_as_pinned_and_the_host_s_requests_read() {
    let full = Output {
        logs: vec![Log {
            resource: "hud".into(),
            message: "hello".into(),
        }],
        errors: vec!["hud/server.lua:3: boom".into()],
        packets: vec![ToServer::Done {
            task: 11,
            results: vec![serde_json::json!(42)],
        }],
        pages: vec![Page::Focus {
            resource: "hud".into(),
            focus: true,
            cursor: false,
        }],
    };
    let empty = Output {
        logs: vec![],
        errors: vec![],
        packets: vec![],
        pages: vec![],
    };
    let mut out = String::new();
    for (name, output) in [("full", &full), ("empty", &empty)] {
        let text = serde_json::to_string(output).unwrap();
        out.push_str(&format!("reply.{name}\t{text}\n"));
    }
    golden(GOLDEN, WRITE, &out);

    // Every request the host's pin holds reads as this side reads requests.
    let requests = std::fs::read_to_string(REQUESTS).unwrap_or_else(|e| panic!("{REQUESTS}: {e}"));
    let mut read = 0;
    for line in requests.lines() {
        let (name, text) = line.split_once('\t').unwrap();
        let request: Result<Request, _> = serde_json::from_str(text);
        assert!(request.is_ok(), "{name}: {:?}", request.err());
        read += 1;
    }
    assert_eq!(read, 7, "one request of each kind");
}
