// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What asks this program to stop from outside its console: Ctrl+C and Ctrl+Break, its window
//! closing, Windows signing out or shutting down, and the signals of a service manager or a closed
//! terminal.
//!
//! Windows ends a program as soon as its handler of a closing window or an ending session returns,
//! and after [about five seconds](https://learn.microsoft.com/windows/console/handlerroutine) at
//! the latest. So the handler never returns from those: the program ends itself when it is done.
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result};

type Handler = Arc<dyn Fn(&'static str) + Send + Sync>;

/// Who is told, the last one given to [`on_stop`].
static HANDLER: Mutex<Option<Handler>> = Mutex::new(None);

/// Calls `handler` with the reason whenever this program is asked to stop, instead of the handler
/// given before.
pub(crate) fn on_stop(handler: impl Fn(&'static str) + Send + Sync + 'static) -> Result<()> {
    let before = HANDLER
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .replace(Arc::new(handler));
    match before {
        Some(_) => Ok(()),
        None => system::listen().context("installing the shutdown handler"),
    }
}

/// Tells the handler, which may never return.
fn told(why: &'static str) {
    let handler = HANDLER
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    if let Some(handler) = handler {
        handler(why);
    }
}

#[cfg(unix)]
mod system {
    /// SIGINT, SIGTERM and SIGHUP.
    pub(super) fn listen() -> anyhow::Result<()> {
        ctrlc::set_handler(|| {
            super::told("Ctrl+C, the service manager, or its terminal closed");
        })?;
        Ok(())
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::told;
    use std::{sync::mpsc, thread};
    use windows::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{
            Console::{
                CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT,
                CTRL_SHUTDOWN_EVENT, SetConsoleCtrlHandler,
            },
            LibraryLoader::GetModuleHandleW,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW,
            WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_ENDSESSION, WNDCLASSW,
        },
    };
    use windows::core::{BOOL, PCWSTR, w};

    /// The class of the window that hears the session end.
    pub(super) const WINDOW: PCWSTR = w!("romevi-server-closing");

    pub(super) fn listen() -> anyhow::Result<()> {
        // SAFETY: `heard` is a handler routine as Windows documents it, and lives for good.
        unsafe { SetConsoleCtrlHandler(Some(heard), true) }?;
        let (send, made) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("romevi-closing".into())
            .spawn(move || {
                let window = window();
                let there = window.is_ok();
                let _ = send.send(window.map(|_| ()));
                if there {
                    messages();
                }
            })?;
        made.recv()??;
        Ok(())
    }

    /// Windows calls it on a thread of its own.
    unsafe extern "system" fn heard(event: u32) -> BOOL {
        match event {
            CTRL_C_EVENT => told("Ctrl+C"),
            CTRL_BREAK_EVENT => told("Ctrl+Break"),
            CTRL_CLOSE_EVENT => told_last("its window closed"),
            CTRL_LOGOFF_EVENT => told_last("Windows signs out"),
            CTRL_SHUTDOWN_EVENT => told_last("Windows shuts down"),
            _ => return false.into(),
        }
        true.into()
    }

    /// Tells it, then stays: Windows ends the program as soon as this would return.
    fn told_last(why: &'static str) -> ! {
        told(why);
        loop {
            thread::park();
        }
    }

    /// A window nobody sees. A program that uses user32.dll, as this one does, hears of the end of
    /// a session only as a window; one that only takes messages is left out.
    fn window() -> windows::core::Result<HWND> {
        // SAFETY: plain calls with a class name and a window procedure that live for good.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(message),
                hInstance: GetModuleHandleW(None)?.into(),
                lpszClassName: WINDOW,
                ..Default::default()
            };
            if RegisterClassW(&raw const class) == 0 {
                return Err(windows::core::Error::from_thread());
            }
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                WINDOW,
                w!("ROME VI server"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                Some(class.hInstance),
                None,
            )
        }
    }

    fn messages() {
        let mut message = MSG::default();
        // SAFETY: `message` is this thread's own; the window is this thread's.
        unsafe {
            while GetMessageW(&raw mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&raw const message);
            }
        }
    }

    unsafe extern "system" fn message(
        window: HWND,
        kind: u32,
        first: WPARAM,
        second: LPARAM,
    ) -> LRESULT {
        match kind {
            // Its first word is 0 when another program kept the session from ending.
            WM_ENDSESSION if first.0 != 0 => told_last("Windows signs out or shuts down"),
            // `taskkill` without /F, or a control panel.
            WM_CLOSE => told_last("another program asked it to close"),
            // SAFETY: the message as it came.
            _ => unsafe { DefWindowProcW(window, kind, first, second) },
        }
    }
}
