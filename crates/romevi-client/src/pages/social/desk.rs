// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What of the player's desktop the open overlay touches: their clipboard, read when they press
//! Control and V, the cursor, moved by the pad's stick, and whether they want motion on the screen.

use windows::Win32::{
    Foundation::{HGLOBAL, POINT},
    System::{
        DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
    },
    UI::WindowsAndMessaging::{
        GetCursorPos, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
        SetCursorPos, SystemParametersInfoW,
    },
};
use windows::core::BOOL;

/// The clipboard's format of text in UTF-16 (`CF_UNICODETEXT`).
const UNICODE_TEXT: u32 = 13;
/// The most of the clipboard pasted, in UTF-16 units: far more than a message holds.
const MAX_PASTE: usize = 64 * 1024;

/// The player's desktop, or a test's.
pub(in crate::pages) trait Desk {
    fn clipboard(&self) -> Option<String>;
    /// Move the cursor this many pixels to the right and down.
    fn move_cursor(&self, right: i32, down: i32);
    /// Whether the player turned motion off in Windows.
    fn still(&self) -> bool;
}

pub(in crate::pages) struct Windows;

impl Desk for Windows {
    fn clipboard(&self) -> Option<String> {
        // SAFETY: the clipboard is opened for this call and closed after it.
        unsafe {
            OpenClipboard(None).ok()?;
            let text = text();
            let _ = CloseClipboard();
            text
        }
    }

    fn still(&self) -> bool {
        let mut moves = BOOL(1);
        // SAFETY: Windows writes one BOOL into ours. When it does not, motion stays on.
        let _ = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some((&raw mut moves).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        !moves.as_bool()
    }

    fn move_cursor(&self, right: i32, down: i32) {
        let mut at = POINT::default();
        // SAFETY: plain calls; the place is written into one of ours.
        unsafe {
            if GetCursorPos(&mut at).is_ok() {
                let _ = SetCursorPos(at.x.saturating_add(right), at.y.saturating_add(down));
            }
        }
    }
}

/// The text on the clipboard, if there is any.
///
/// # Safety
/// The clipboard is open.
unsafe fn text() -> Option<String> {
    // SAFETY: the clipboard's own memory, locked while it is read and as long as it says it is.
    unsafe {
        let memory = HGLOBAL(GetClipboardData(UNICODE_TEXT).ok()?.0);
        let units = GlobalLock(memory).cast::<u16>();
        if units.is_null() {
            return None;
        }
        let length = GlobalSize(memory) / std::mem::size_of::<u16>();
        let units = std::slice::from_raw_parts(units, length.min(MAX_PASTE));
        let end = units
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..end]);
        let _ = GlobalUnlock(memory);
        Some(text).filter(|text| !text.is_empty())
    }
}
