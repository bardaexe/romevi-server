// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pins of what the game and the page host tell each other (refactor stage S0): one line of
//! every message both ways, as [`romevi_nui::ipc::write`] writes it, in
//! `docs/design/refactor/pins/nui-ipc.txt` (`name<TAB>line`). A game and a host of different
//! builds must still understand each other, so a change here is a change of their contract.
//! When one is meant, write the file again and commit it with the change:
//!
//! ```text
//! ROMEVI_PIN_WRITE=1 cargo test -p romevi-nui --test ipc_pins
//! ```

use romevi_nui::ipc::{self, FromHost, PHASES, PHONE_VIEW, Press, ToHost};
use serde_json::json;

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/design/refactor/pins/nui-ipc.txt"
);
const WRITE: &str = "ROMEVI_PIN_WRITE=1 cargo test -p romevi-nui --test ipc_pins";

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

/// Each message's name; a new one does not compile until it is named (and pinned) here.
fn to_host_name(message: &ToHost) -> &'static str {
    match message {
        ToHost::Page { .. } => "page",
        ToHost::File { .. } => "file",
        ToHost::Unload { .. } => "unload",
        ToHost::Message { .. } => "message",
        ToHost::View { .. } => "view",
        ToHost::Press { .. } => "press",
        ToHost::ViewClose { .. } => "view_close",
        ToHost::Focus { .. } => "focus",
        ToHost::ViewFocus { .. } => "view_focus",
        ToHost::ViewSeen { .. } => "view_seen",
        ToHost::Reply { .. } => "reply",
        ToHost::Resize { .. } => "resize",
        ToHost::Audio { .. } => "audio",
        ToHost::Sound { .. } => "sound",
        ToHost::MouseMove { .. } => "mouse_move",
        ToHost::MouseLeave => "mouse_leave",
        ToHost::MouseButton { .. } => "mouse_button",
        ToHost::Wheel { .. } => "wheel",
        ToHost::Key { .. } => "key",
        ToHost::Frame { .. } => "frame",
        ToHost::Quit => "quit",
    }
}

fn from_host_name(message: &FromHost) -> &'static str {
    match message {
        FromHost::Alive { .. } => "alive",
        FromHost::Read { .. } => "read",
        FromHost::Hung { .. } => "hung",
        FromHost::Callback { .. } => "callback",
        FromHost::Log { .. } => "log",
    }
}

fn line<T: serde::Serialize>(message: &T) -> String {
    let mut bytes = Vec::new();
    ipc::write(&mut bytes, message).unwrap();
    assert_eq!(bytes.pop(), Some(b'\n'), "one line each");
    String::from_utf8(bytes).unwrap()
}

#[test]
fn the_game_and_the_host_s_lines_are_as_pinned() {
    let to_host = [
        ToHost::Page {
            resource: "hud".into(),
            version: "abc123".into(),
            server: "srv1".into(),
            index: json!({"page": "index.html", "files": []}),
        },
        ToHost::File {
            id: 7,
            size: Some(3),
        },
        ToHost::File { id: 8, size: None },
        ToHost::Unload {
            resource: "hud".into(),
        },
        ToHost::Message {
            resource: "hud".into(),
            data: json!({"action": "open"}),
            view: None,
        },
        ToHost::Message {
            resource: "hud".into(),
            data: json!({"clock": "12:00"}),
            view: Some(2),
        },
        ToHost::View {
            view: 2,
            resource: "hud".into(),
            page: "ui/screen.html".into(),
            width: 1280,
            height: 720,
            transparent: false,
            fps: 30,
            frame: 420,
            turned: false,
        },
        ToHost::Press {
            view: PHONE_VIEW,
            press: Press::Back,
        },
        ToHost::ViewClose { view: 2 },
        ToHost::Focus {
            resource: "hud".into(),
            focus: true,
            cursor: false,
        },
        ToHost::ViewFocus {
            view: 2,
            focus: true,
            cursor: true,
        },
        ToHost::ViewSeen {
            view: 2,
            seen: false,
        },
        ToHost::Reply {
            id: 4,
            status: 200,
            body: json!([1, 2]),
        },
        ToHost::Resize {
            width: 1920,
            height: 1080,
        },
        ToHost::Audio {
            volume: 0.5,
            muted: false,
        },
        ToHost::Sound {
            memory: Some(0x1a4),
        },
        ToHost::Sound { memory: None },
        ToHost::MouseMove { x: 10.5, y: 20.0 },
        ToHost::MouseLeave,
        ToHost::MouseButton {
            button: 2,
            down: true,
        },
        ToHost::Wheel { delta: -120.0 },
        ToHost::Key {
            key: 65,
            down: true,
            text: Some("a".into()),
        },
        ToHost::Frame { at: 1_234_567 },
        ToHost::Quit,
    ];
    let from_host = [
        FromHost::Alive {
            turned_ms: 4200,
            phase: "paint".into(),
            views_seen: true,
        },
        FromHost::Read {
            id: 7,
            resource: "hud".into(),
            path: "index.html".into(),
        },
        FromHost::Hung {
            resource: "hud".into(),
            view: None,
        },
        FromHost::Hung {
            resource: "hud".into(),
            view: Some(2),
        },
        FromHost::Callback {
            resource: "hud".into(),
            name: "close".into(),
            id: 9,
            body: json!({"why": "done"}),
            view: None,
        },
        FromHost::Callback {
            resource: "hud".into(),
            name: "vote".into(),
            id: 10,
            body: json!({"yes": true}),
            view: Some(2),
        },
        FromHost::Log {
            text: "hud: script error".into(),
        },
    ];
    let mut out = String::new();
    let mut names = std::collections::BTreeSet::new();
    for message in &to_host {
        let text = line(message);
        let read: ToHost = ipc::read(&mut format!("{text}\n").as_bytes())
            .unwrap()
            .unwrap();
        assert_eq!(&read, message);
        let mut name = format!("to_host.{}", to_host_name(message));
        if !names.insert(name.clone()) {
            name.push_str(".2");
            assert!(names.insert(name.clone()));
        }
        out.push_str(&format!("{name}\t{text}\n"));
    }
    for message in &from_host {
        let text = line(message);
        let read: FromHost = ipc::read(&mut format!("{text}\n").as_bytes())
            .unwrap()
            .unwrap();
        assert_eq!(&read, message);
        let mut name = format!("from_host.{}", from_host_name(message));
        if !names.insert(name.clone()) {
            name.push_str(".2");
            assert!(names.insert(name.clone()));
        }
        out.push_str(&format!("{name}\t{text}\n"));
    }
    out.push_str(&format!("phases\t{}\n", PHASES.join(" ")));
    out.push_str(&format!("max_line\t{}\n", ipc::MAX_LINE));
    golden(GOLDEN, WRITE, &out);
}
