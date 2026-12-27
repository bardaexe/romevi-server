// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The catalogue against the guards that are put in, and against its document. When the
//! catalogue changes on purpose, write the document again and commit it with the change:
//!
//! ```text
//! ROMEVI_PIN_WRITE=1 cargo test -p romevi-game crashes
//! ```

use super::{State, crashes, document, known};
use crate::guards::{engine, missing_parts};
use std::collections::BTreeSet;

const DOCUMENT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/framework/CRASHES.md"
);
const WRITE: &str = "ROMEVI_PIN_WRITE=1 cargo test -p romevi-game crashes";

#[test]
fn every_guard_a_crash_names_is_put_in() {
    let names = engine::every_site_name();
    for crash in crashes() {
        if let Some(guard) = crash.guard {
            assert!(
                names.contains(&guard),
                "{}: no guard named {guard:?}",
                crash.id
            );
        }
    }
}

#[test]
fn every_guard_put_in_is_in_exactly_one_crash() {
    for name in engine::every_site_name() {
        let records = crashes().filter(|crash| crash.guard == Some(name)).count();
        assert_eq!(records, 1, "guard {name:?} is in {records} crashes");
    }
}

#[test]
fn every_crash_has_its_own_id() {
    let mut ids = BTreeSet::new();
    for crash in crashes() {
        assert!(ids.insert(crash.id), "{} twice", crash.id);
    }
}

#[test]
fn a_guarded_crash_has_the_offset_its_engine_guard_names() {
    for (name, offset) in engine::CRASHES.into_iter().chain(missing_parts::CRASHES) {
        let crash = crashes()
            .find(|crash| crash.guard == Some(name))
            .unwrap_or_else(|| panic!("no crash for {name}"));
        assert!(
            crash.offsets.contains(&offset),
            "{}: not at {offset:#X}",
            crash.id
        );
        assert_eq!(crash.state, State::Guarded, "{}", crash.id);
    }
}

#[test]
fn a_fault_at_a_cataloged_offset_is_known() {
    let queue = known(0x24_26C2).expect("the command queue's trap");
    assert_eq!(queue.id, "deferred-command-queue-full");
    let restart = known(0x3DE_5D73).expect("the script call stack's end");
    assert_eq!(restart.id, "script-call-stack-full");
    let taken = known(0x258_E3B2).expect("the stream registration's trap");
    assert_eq!(taken.id, "stream-name-taken");
    assert!(known(1).is_none());
    let base = 0x1_4000_0000;
    let found = super::at(base, base + 0x24_26C2).map(|crash| crash.id);
    assert_eq!(found, Some("deferred-command-queue-full"));
    assert!(super::at(base, base - 1).is_none());
}

#[test]
fn the_document_is_the_catalogue() {
    let actual = document();
    if std::env::var("ROMEVI_PIN_WRITE").as_deref() == Ok("1") {
        std::fs::write(DOCUMENT, &actual).unwrap_or_else(|error| panic!("{DOCUMENT}: {error}"));
        return;
    }
    let expected = std::fs::read_to_string(DOCUMENT)
        .unwrap_or_else(|error| panic!("{DOCUMENT}: {error}; write it with {WRITE}"))
        .replace("\r\n", "\n");
    assert!(
        expected == actual,
        "the crash catalogue changed; if that is meant, write the document with {WRITE}"
    );
}
