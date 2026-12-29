// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! NUI in the game: the pages (`ui_page`) of the server's resources, drawn over the game.
//!
//! The pages run in `romevi-nui.exe`, a process beside the game (crate `romevi-nui`). This module
//! starts it, tells it which pages to show and what the server says to them, and is what the game
//! runtime calls with the mouse and keyboard (`romevi_input_v1`); `crate::pages::compose` draws the
//! picture into the game's frames (`romevi_present_v1`). Resources have no say here: every word to
//! a page comes from the server. The pages' sound follows the game's ([`romevi_nui::audio`]): this
//! side measures the game, the host sets its own sound to match.
//!
//! The host runs locked down ([`romevi_nui::launch`]) and reads nothing of the player's: the
//! files of a page are read here, from the cache, when the host asks for one of a page it
//! shows. It runs above normal priority, so a game that fills the processor does not starve it.
//! It says once a second how long ago its main loop last turned and in which step
//! ([`FromHost::Alive`](romevi_nui::ipc::FromHost::Alive)); a host that goes silent (no processor time, or frozen), whose loop
//! stops, that crashes, or has a page whose script never returns is ended and started again
//! (without that page, until its resource sends it again). Five failures in ten minutes make
//! the next start wait a minute, then longer, up to five (`watchdog::Backoff`); a host that runs five
//! minutes clears them. Pages come one after
//! another as they download: a start waits until they stop coming, and a host started without
//! the network a page's sites need is started again once for all of them (`watchdog::Arrivals`). One
//! host runs at a time.
//!
//! The framework has pages of its own too ([`Builtin`]: the server's radio,
//! `crate::pages::radio`), shown the same way, whose files are in this DLL.

/// The host program, in `nui\` beside the DLL with the libraries and plugins it loads (an older
/// package has it beside the DLL).
pub(super) const HOST: &str = "romevi-nui.exe";

pub(super) const HOST_FOLDER: &str = "nui";

mod builtin;
mod focus;
mod holders;
mod input;
mod process;
mod sound;
mod talk;
#[cfg(test)]
mod tests;
mod turn;
mod view;
mod watchdog;
mod world_input;

pub use builtin::{Builtin, is_framework_page, remove_builtin, reshow_builtin};
pub use focus::{focused, picture, release_focus, released};
pub(crate) use focus::{focused_view, take_from_views, view_focus};
pub use input::{
    ESCAPE_HOLD, Held, Input, KEY_CODE, KEYBOARD, POINTER, Pad, input, keys_for_functions,
};
pub(crate) use input::{
    LEFT_BUTTON, MIDDLE_BUTTON, NOTCH_PIXELS, RIGHT_BUTTON, flags, keys_of, scrolled, typed,
};
pub(crate) use process::possible;
pub(crate) use process::raise_this_thread;
pub use process::start;
pub(crate) use sound::record_sound;
pub use talk::{callbacks, callbacks_waiting, deliver, fail, page, pages, presented, unload};
pub(crate) use talk::{
    hears_views_seen, press, reshow_with_sites, view, view_close, view_message, view_seen,
};
pub(crate) use view::page_file;
