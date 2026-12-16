// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the pin tests share: the list of pinned lines and the comparison with a golden file.

#![allow(dead_code)]

/// The pinned entries, in the order they are written.
#[derive(Default)]
pub struct Pins(Vec<(String, String)>);

impl Pins {
    pub fn text(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let (name, value) = (name.into(), value.into());
        assert!(
            !name.contains(['\t', '\n']) && !value.contains(['\t', '\n', '\r']),
            "{name}: a pin is one line"
        );
        assert!(
            self.0.iter().all(|(seen, _)| *seen != name),
            "{name} pinned twice"
        );
        self.0.push((name, value));
    }

    pub fn bytes(&mut self, name: impl Into<String>, value: &[u8]) {
        self.text(name, hex(value));
    }

    pub fn render(&self) -> String {
        self.0
            .iter()
            .map(|(name, value)| format!("{name}\t{value}\n"))
            .collect()
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Compare with the golden file, or write it when `ROMEVI_PIN_WRITE=1`.
pub fn golden(path: &str, write: &str, actual: &str) {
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
