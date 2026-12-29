// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pins of what the launcher, the overlay's host and the game tell each other
//! (`romevi_nui::social::ipc`): one line of every word, in
//! `docs/design/refactor/pins/social-ipc.txt` (`name<TAB>line`). The launcher is another
//! repository's and writes these lines itself, so a change here is a change of its contract:
//!
//! ```text
//! ROMEVI_PIN_WRITE=1 cargo test -p romevi-nui --test social_ipc_pins
//! ```

use romevi_nui::{
    ipc,
    social::ipc::{FromSocial, Input, Starting, ToSocial},
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/design/refactor/pins/social-ipc.txt"
);

/// `words` as lines of the pin, each named after its tag; each reads back as itself.
fn lines<Word>(from: &str, words: &[Word]) -> String
where
    Word: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    words
        .iter()
        .map(|word| {
            let mut line = Vec::new();
            ipc::write(&mut line, word).unwrap();
            let read: Word = ipc::read(&mut line.as_slice()).unwrap().unwrap();
            assert_eq!(&read, word);
            let tag = serde_json::to_value(word).unwrap()["t"].clone();
            format!(
                "{from}.{}\t{}",
                tag.as_str().unwrap(),
                String::from_utf8(line).unwrap()
            )
        })
        .collect()
}

#[test]
fn the_overlay_s_lines_are_as_pinned() {
    let mut actual = lines(
        "starting",
        &[
            Starting::Started {
                picture: r"Local\romevi-social-0123456789abcdef0123456789abcdef".into(),
                input: r"\\.\pipe\romevi-social-0123456789abcdef0123456789abcdef".into(),
                isolation: "container".into(),
            },
            Starting::Failed {
                why: "a job: denied".into(),
            },
        ],
    );
    actual += &lines(
        "from_social",
        &[
            FromSocial::Alive {
                turned_ms: 3,
                phase: "rest".into(),
            },
            FromSocial::Read {
                id: 1,
                path: "index.html".into(),
            },
            FromSocial::Call {
                id: 2,
                name: "friends".into(),
                args: json!({"after": 1}),
            },
            FromSocial::Copy {
                text: "copied".into(),
            },
            FromSocial::Log {
                text: "a note".into(),
            },
        ],
    );
    actual += &lines(
        "to_social",
        &[
            ToSocial::File {
                id: 1,
                size: Some(3),
            },
            ToSocial::File { id: 1, size: None },
            ToSocial::Reply {
                id: 2,
                ok: true,
                body: json!([1]),
            },
            ToSocial::Changed,
            ToSocial::Quit,
        ],
    );
    actual += &lines(
        "input",
        &[
            Input::Shown { open: true },
            Input::Resize {
                width: 2560,
                height: 1440,
            },
            Input::MouseMove { x: 10.5, y: 20.0 },
            Input::MouseButton {
                button: 0,
                down: true,
            },
            Input::Wheel { delta: -100.0 },
            Input::Key {
                key: 65,
                down: true,
                text: Some("a".into()),
                paste: None,
            },
            Input::Key {
                key: 86,
                down: true,
                text: None,
                paste: Some("pasted".into()),
            },
            Input::Frame { at: 1_234_567 },
        ],
    );
    if std::env::var("ROMEVI_PIN_WRITE").as_deref() == Ok("1") {
        std::fs::write(GOLDEN, &actual).unwrap();
        return;
    }
    let pinned = std::fs::read_to_string(GOLDEN)
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(
        pinned, actual,
        "the launcher writes these lines itself; if the change is meant, write the pin again \
         (this file's first lines) and change the launcher with it"
    );
}

/// The heartbeat and a panic's note are written by the code both hosts share, in the pages'
/// host's words: the launcher must read them as the overlay's.
#[test]
fn both_hosts_say_they_run_in_the_same_line() {
    let mut line = Vec::new();
    ipc::write(
        &mut line,
        &ipc::FromHost::Alive {
            turned_ms: 7,
            phase: "spin".into(),
            views_seen: true,
        },
    )
    .unwrap();
    ipc::write(&mut line, &ipc::FromHost::Log { text: "x".into() }).unwrap();
    let mut input = line.as_slice();
    assert_eq!(
        ipc::read::<FromSocial>(&mut input).unwrap(),
        Some(FromSocial::Alive {
            turned_ms: 7,
            phase: "spin".into()
        })
    );
    assert_eq!(
        ipc::read::<FromSocial>(&mut input).unwrap(),
        Some(FromSocial::Log { text: "x".into() })
    );
}
