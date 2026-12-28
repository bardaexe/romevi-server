// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What ends the loading screen while a resource holds the player's spawn, as the pages and the
//! resources' natives say it.

use super::rule::Shows;
use crate::game::natives::script_camera;
use crate::pages::host;

/// What a resource has for the player to see before the spawn. A page with the focus counts once the
/// pages' picture has something on it.
pub(super) fn now() -> Option<Shows> {
    if script_camera::shown() {
        return Some(Shows::Camera);
    }
    let picture = host::picture().and_then(|picture| picture.peek());
    let page = host::focused() && picture.is_some_and(|picture| picture.visible);
    page.then_some(Shows::Page)
}
