// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the social host is told and says: JSON, a line each, written and read as the pages'
//! host's words are ([`crate::ipc::write`], [`crate::ipc::read`]). The launcher and the host talk
//! on the two control pipes; the game only writes, to the input pipe: the player's input, and that
//! a frame is presented.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// From the launcher to the host.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ToSocial {
    /// The file [`FromSocial::Read`] asked for: its `size` bytes follow this line. `None`: there
    /// is no such file.
    File { id: u64, size: Option<u64> },
    /// The answer to [`FromSocial::Call`]: what the call gives (`ok`), or the error it ends with.
    Reply { id: u64, ok: bool, body: Value },
    /// The launcher's state changed: the page asks for what it shows again.
    Changed,
    /// The game or the launcher is closing.
    Quit,
}

/// From the host to the launcher.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum FromSocial {
    /// The host runs: once a second, as the pages' host says it
    /// ([`FromHost::Alive`](crate::ipc::FromHost::Alive)).
    Alive { turned_ms: u64, phase: String },
    /// The page loads one of its files: answer with [`ToSocial::File`].
    Read { id: u64, path: String },
    /// The page called the launcher's function `name`: answer with [`ToSocial::Reply`].
    Call { id: u64, name: String, args: Value },
    /// The player copied `text` in the overlay: it goes on their clipboard.
    Copy { text: String },
    /// Something worth the log.
    Log { text: String },
}

/// The first line of the starting process (`romevi-nui.exe --social-start`), before the host's
/// own words on the same pipe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Starting {
    /// The host starts: the names the game opens its two links by, and how the host is held
    /// (`container`, or `wine` under Wine and Proton, which enforce none of it).
    Started {
        picture: String,
        input: String,
        isolation: String,
    },
    /// It cannot be started here.
    Failed { why: String },
}

/// From the game to the host, on the input pipe: the player's input while the overlay is open,
/// and whether it is. Places are in pixels of the game's frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Input {
    /// The overlay is wanted open, or closed: the page draws for it.
    Shown {
        open: bool,
    },
    /// The game's frame is this large now.
    Resize {
        width: u32,
        height: u32,
    },
    MouseMove {
        x: f32,
        y: f32,
    },
    /// A mouse button (0 left, 1 middle, 2 right) went down or up.
    MouseButton {
        button: u8,
        down: bool,
    },
    /// The wheel turned, in pixels.
    Wheel {
        delta: f32,
    },
    /// A key (Windows virtual key) went down or up; `text` is what it types. `paste` is the
    /// player's clipboard, with Control and V alone.
    Key {
        key: u32,
        down: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paste: Option<String>,
    },
    /// A frame is presented, a generated one or the game's own. Said while the host wants to hear
    /// of them (`crate::shm::Shared::want_frames`), with the time it is (`crate::shm::clock`).
    Frame {
        at: u64,
    },
}

/// The cursor's shapes the game is asked for, as the picture's header carries them
/// (`crate::shm::Shared::set_cursor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Cursor {
    Arrow = 0,
    Hand = 1,
    Text = 2,
    Move = 3,
    Horizontal = 4,
    Vertical = 5,
    Forbidden = 6,
}

impl Cursor {
    pub const ALL: [Cursor; 7] = [
        Cursor::Arrow,
        Cursor::Hand,
        Cursor::Text,
        Cursor::Move,
        Cursor::Horizontal,
        Cursor::Vertical,
        Cursor::Forbidden,
    ];

    /// The shape number `value` names; the arrow for any other.
    pub fn of(value: u32) -> Self {
        Self::ALL
            .into_iter()
            .find(|shape| *shape as u32 == value)
            .unwrap_or(Cursor::Arrow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_this_game_does_not_know_is_the_arrow() {
        for shape in Cursor::ALL {
            assert_eq!(Cursor::of(shape as u32), shape);
        }
        assert_eq!(Cursor::of(7), Cursor::Arrow);
        assert_eq!(Cursor::of(u32::MAX), Cursor::Arrow);
    }

    #[test]
    fn the_game_can_say_nothing_but_input_and_frames() {
        // What a word of the launcher's or of the pages' host's would be on the input pipe.
        for other in [
            r#"{"t":"reply","id":1,"ok":true,"body":null}"#,
            r#"{"t":"file","id":1,"size":3}"#,
            r#"{"t":"changed"}"#,
            r#"{"t":"quit"}"#,
            r#"{"t":"page","resource":"hud","version":"1","server":"s1","index":{}}"#,
            r#"{"t":"message","resource":"hud","data":1}"#,
        ] {
            assert!(serde_json::from_str::<Input>(other).is_err(), "{other}");
        }
    }
}
