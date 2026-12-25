// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The social host (`romevi-nui.exe --social`): one page, the player's own overlay, drawn as the
//! pages' host draws the servers' ([`romevi_nui::social`]). The launcher answers its page; the
//! game gives it the input and shows its picture.

mod overlay;
mod page;
mod words;

use overlay::Overlay;
use romevi_nui::{launch::steps::Steps, shm::Shared};

use super::*;

/// The page has not answered a question for this long: its script does not return. The host ends,
/// and the next press of the key starts another.
const PAGE_HUNG: Duration = Duration::from_secs(20);
/// The exit code of a host whose page crashed or hung.
const PAGE_LOST: i32 = 3;

/// `--social`: run the overlay's host until the launcher goes. `input` is the game's pipe,
/// `steps` what its start took until now.
pub(super) fn run(arguments: &Arguments, input: usize, steps: Steps) -> ! {
    let picture =
        Shared::from_handle(arguments.frame).unwrap_or_else(|e| fail("the picture's memory", &e));
    let (words, waker) = words::listen(connect(arguments), input);
    let mut overlay = Overlay::new(picture, (arguments.width, arguments.height), waker, steps)
        .unwrap_or_else(|e| fail("starting the overlay", &e));
    while overlay.turn(&words) {
        let silent = overlay.state.silent(Instant::now());
        if overlay
            .page
            .lost(&overlay.canvas.webview, PAGE_HUNG, silent)
        {
            overlay.tell();
            std::process::exit(PAGE_LOST);
        }
        TURNED.store(since_born().max(1), Ordering::Release);
        phase(Phase::Rest);
        if !overlay.rest(&words) {
            break;
        }
    }
    // As the pages' host: the engine's threads do not all end by themselves.
    std::process::exit(0);
}
