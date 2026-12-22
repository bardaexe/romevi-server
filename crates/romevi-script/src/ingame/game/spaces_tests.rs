// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game keeps a space for every resource with in-game functions, however many there are.
use super::*;

/// 300 resources each get their own space, the 65th and later too, and each keeps its own.
#[test]
fn hundreds_of_resources_each_get_a_space() {
    const COUNT: usize = 300;
    let mut runner = Runner::new(None);
    for index in 0..COUNT {
        runner.surface(&format!("r{index}")).unwrap();
    }
    assert_eq!(runner.resources().len(), COUNT);
    runner.forget("r64");
    assert_eq!(runner.resources().len(), COUNT - 1);
    assert!(!runner.resources().contains(&"r64".to_owned()));
    assert!(runner.resources().contains(&"r299".to_owned()));
}
