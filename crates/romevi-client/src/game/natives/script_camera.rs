// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether a resource shows the world through a camera of its own (`RENDER_SCRIPT_CAMS`): the
//! framework's camera over the sky (`crate::world::sky`) gives way to it.

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

static SHOWN: AtomicBool = AtomicBool::new(false);

/// What a call of `native` with `args` says of it, if anything.
fn shows(native: &romevi_natives::Native, args: &[Value]) -> Option<bool> {
    if native.name != "RENDER_SCRIPT_CAMS" {
        return None;
    }
    let wire = romevi_natives::prepare(native, args).ok()?;
    let render = wire.first()?;
    render
        .as_bool()
        .or_else(|| render.as_i64().map(|number| number != 0))
}

/// A resource ran `native` with `args`, and the game took it.
pub(crate) fn note(native: &romevi_natives::Native, args: &[Value]) {
    if let Some(shown) = shows(native, args) {
        SHOWN.store(shown, Ordering::Release);
    }
}

pub(crate) fn shown() -> bool {
    SHOWN.load(Ordering::Acquire)
}

/// Another server's resources come: none has shown a camera yet.
pub(crate) fn forget() {
    SHOWN.store(false, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_the_call_that_shows_script_cameras_says_so() {
        let table = romevi_natives::table();
        let render = table.find("RENDER_SCRIPT_CAMS").expect("in the table");
        assert_eq!(shows(render, &[json!(true)]), Some(true));
        assert_eq!(shows(render, &[json!(false)]), Some(false));
        let other = table.find("CLEAR_FOCUS").expect("in the table");
        assert_eq!(shows(other, &[]), None);
    }
}
