// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `romevi-nui.exe`: the browser engine (Servo) beside the game.
//!
//! Started by the game, locked down ([`romevi_nui::launch`]), with the handles of its two pipes
//! and of the picture's memory:
//!
//! ```text
//! romevi-nui --control-in <handle> --control-out <handle> --frame <handle> --width 1920 --height 1080
//! ```
//!
//! It ends when the game closes the pipes.
//!
//! With `--social` first, and `--input <handle>`, it is the player's own overlay instead
//! ([`social`]); with `--social-start` it starts that one, for a launcher that does not
//! know `romevi-nui-start.exe`.
//!
//! One thread (`main`) does everything the player sees: the engine's turns, the game's words
//! and input, the pictures. Another (`romevi-nui-alive`) tells the game once a second how long
//! ago that loop last finished a turn and which step it is in
//! ([`FromHost::Alive`](romevi_nui::ipc::FromHost::Alive)), so a host that gets no processor
//! time is told from one whose loop is stuck. A panic in any thread is written to the game's
//! log before the program ends.
use romevi_nui::{
    launch::{
        starter::{self, values},
        steps::{self, Steps},
    },
    shm::Shared,
};
use servo::{RenderingContext, Servo, ServoBuilder, SoftwareRenderingContext, WebViewBuilder};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    os::windows::io::{FromRawHandle, RawHandle},
    rc::Rc,
    sync::{Mutex, atomic::Ordering},
    time::{Duration, Instant},
};

mod arguments;
mod canvas;
mod engine;
mod frames;
mod input;
mod pages;
mod reading;
mod social;
mod turn;
mod views;

use arguments::*;
use canvas::*;
use engine::*;
use frames::*;
use input::*;
use pages::*;
use reading::*;
use turn::*;
use views::*;

/// How long the main loop rests between two turns at most: what the engine, the game or the launcher
/// has for it wakes it at once.
const TURN_REST: Duration = Duration::from_millis(25);
/// The exit code of a command line that says nothing to do.
const NOT_STARTED_RIGHT: i32 = 2;

/// Nothing can be shown: why, and the end.
fn fail(what: &str, error: &dyn std::fmt::Display) -> ! {
    eprintln!("romevi-nui: {what}: {error}");
    std::process::exit(1);
}

/// A picture of `width` x `height` for the engine to draw into, current, whose frames start with
/// `frames`.
fn drawing(
    width: u32,
    height: u32,
    frames: &Rc<Frames>,
) -> Result<Rc<dyn RenderingContext>, String> {
    let size = dpi::PhysicalSize::new(width, height);
    let context = SoftwareRenderingContext::new_with_refresh_driver(size, Rc::clone(frames) as _)
        .map_err(|error| format!("{error:?}"))?;
    context
        .make_current()
        .map_err(|error| format!("{error:?}"))?;
    Ok(Rc::new(context))
}

/// Whether the pictures' numbers are asked for.
fn stats_wanted() -> bool {
    std::env::var("ROMEVI_NUI_STATS").as_deref() == Ok("1")
}

/// Take the two control pipes of `arguments`: words, the heartbeat and panics go out from now
/// on. The pipe the words come in on.
fn connect(arguments: &Arguments) -> File {
    // SAFETY: whoever started this process handed it these two pipe ends, for it alone.
    let (input, output) = unsafe {
        (
            File::from_raw_handle(arguments.input as RawHandle),
            File::from_raw_handle(arguments.output as RawHandle),
        )
    };
    let _ = OUTPUT.set(Mutex::new(output));
    report_panics();
    heartbeat();
    input
}

fn main() {
    BORN.get_or_init(Instant::now);
    let runs = steps::now();
    let mut args = std::env::args().skip(1).peekable();
    let mode = args.next_if(|name| name.starts_with("--social"));
    let values = values(args);
    if mode.as_deref() == Some("--social-start") {
        starter::start(&values);
    }
    if mode.is_some() {
        // The player's overlay is ROME VI's own page: it has no part in what servers' pages may reach.
        without_media();
    } else {
        // Before any other thread, and before the libraries that connect.
        romevi_nui::guard::start();
        #[cfg(feature = "media")]
        prepare_media();
    }
    let Some(arguments) = arguments(&values) else {
        eprintln!(
            "romevi-nui is started by the game: --control-in <handle> --control-out <handle> --frame <handle> --width <w> --height <h>"
        );
        std::process::exit(NOT_STARTED_RIGHT);
    };
    match (mode, number(&values, "--input")) {
        (Some(_), Some(input)) => {
            let begun = values.get(steps::ARGUMENT).map(String::as_str);
            let steps = Steps::new(begun, runs);
            social::run(&arguments, input, steps)
        }
        (Some(_), None) => fail("--social", &"it needs --input <handle>"),
        (None, _) => run_pages(&arguments),
    }
}
