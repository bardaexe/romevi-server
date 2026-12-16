// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

#[test]
fn internal_names_are_left_out() {
    assert!(super::internal("__resourceName"));
    assert!(super::internal("Thread.__x"));
    assert!(!super::internal("Thread.Wait"));
}
