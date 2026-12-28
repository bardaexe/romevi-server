// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pins of the runtime module's contract, the host's side (refactor stage S0): the entry
//! points' and the native bridge's signatures, and the JSON of every request the host sends
//! (`docs/design/refactor/pins/script-requests.txt`). The runtime module's own test
//! (`romevi-script-plugin`) reads every pinned request, and this one reads the runtime's
//! pinned reply (`script-replies.txt`), so the two sides are held to the same bytes.
//! When a change is meant, write the file again and commit it with the change:
//!
//! ```text
//! ROMEVI_PIN_WRITE=1 cargo test -p romevi-script-loader bridge_pins
//! ```

use super::*;
use crate::entries::{AbiVersion, Create};
use romevi_session::packet::{Function, Keys};

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/design/refactor/pins/script-requests.txt"
);
const REPLIES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/design/refactor/pins/script-replies.txt"
);
const WRITE: &str = "ROMEVI_PIN_WRITE=1 cargo test -p romevi-script-loader bridge_pins";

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

/// Each request's name; a new one does not compile until it is named (and pinned) here.
fn name(request: &Request) -> &'static str {
    match request {
        Request::Define { .. } => "define",
        Request::Forget { .. } => "forget",
        Request::Run { .. } => "run",
        Request::Send { .. } => "send",
        Request::Cancel { .. } => "cancel",
        Request::Frame { .. } => "frame",
        Request::Callback { .. } => "callback",
    }
}

#[test]
fn the_entry_points_keep_their_signatures() {
    assert_eq!(ABI_VERSION, 4);
    // A type that changed does not compile.
    fn types(
        bridge: NativeBridge,
        abi: AbiVersion,
        create: Create,
        submit: Submit,
        read: Read,
        destroy: Destroy,
    ) {
        let _: unsafe extern "C" fn(u32, u64, *const u8, usize, *mut u8, usize) -> isize = bridge;
        let _: unsafe extern "C" fn() -> u32 = abi;
        let _: unsafe extern "C" fn(Option<NativeBridge>) -> u64 = create;
        let _: unsafe extern "C" fn(u64, *const u8, usize) -> i32 = submit;
        let _: unsafe extern "C" fn(u64, *mut u8, usize) -> usize = read;
        let _: unsafe extern "C" fn(u64) = destroy;
    }
    let _ = types;
    assert_eq!(std::mem::size_of::<Option<NativeBridge>>(), 8);
}

#[test]
fn the_requests_are_as_pinned_and_the_runtime_s_reply_reads() {
    let source = "function(x) return x end".to_owned();
    let function = Function {
        hash: Function::hash_of("hud/server.lua", 3, &source),
        source,
        file: "hud/server.lua".into(),
        line: 3,
        names: vec!["Echo".into()],
    };
    let args = [serde_json::json!(1), serde_json::json!("two")];
    let data = serde_json::json!({"step": 2});
    let keys = Keys {
        held: vec![1, 87],
        pressed: vec![87],
        released: vec![4],
        screens: Default::default(),
        focus: Some(3),
    };
    let body = serde_json::json!({"why": "done"});
    let requests = [
        Request::Define {
            resource: "hud",
            function: &function,
            compatible: true,
        },
        Request::Forget { resource: "hud" },
        Request::Run {
            resource: "hud",
            task: 11,
            function: &function.hash,
            args: &args,
        },
        Request::Send {
            resource: "hud",
            task: 11,
            data: &data,
        },
        Request::Cancel {
            resource: "hud",
            task: 11,
        },
        Request::Frame {
            milliseconds: 1500,
            server_clock: Some(86_400_250),
            keys: &keys,
        },
        Request::Callback {
            resource: "hud",
            name: "close",
            id: 9,
            body: &body,
        },
    ];
    let mut out = String::new();
    for request in &requests {
        let text = serde_json::to_string(request).unwrap();
        out.push_str(&format!("request.{}\t{text}\n", name(request)));
    }
    golden(GOLDEN, WRITE, &out);

    // The runtime's pinned reply reads as the host reads every reply.
    let replies = std::fs::read_to_string(REPLIES).unwrap_or_else(|e| panic!("{REPLIES}: {e}"));
    let mut read = 0;
    for line in replies.lines() {
        let (name, text) = line.split_once('\t').unwrap();
        if name.starts_with("reply.") {
            let output: Result<Output, _> = serde_json::from_str(text);
            assert!(output.is_ok(), "{name}: {output:?}");
            read += 1;
        }
    }
    assert!(read > 0, "{REPLIES} has replies");
}
