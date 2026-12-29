// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game and the NUI host tell each other: JSON, a line each, over the two pipes the
//! game gives the host when it starts it ([`crate::launch`]). Nothing else can reach them. A
//! file's bytes follow its [`ToHost::File`] line as they are.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufRead, Write};

/// The longest line: a server's message to a page (a packet) with room for its wrapping.
pub const MAX_LINE: usize = 2 * 1024 * 1024;

/// The view of the app open in the game's phone: one at a time. Its page has `Nui.phone`, and no
/// `Nui.dui` (`assets/bridge.js` knows it by this number).
pub const PHONE_VIEW: u32 = u32::MAX;

/// A button of the phone's own, pressed: what the page in the phone is told of the arrows, of
/// accept and of back, whatever the player holds ([`ToHost::Press`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Press {
    Up,
    Down,
    Left,
    Right,
    Accept,
    Back,
}

/// The steps of the host's main loop, as [`FromHost::Alive`] names them: `start` (until its
/// first turn is done: the engine and its graphics are set up, the frame holder loads), `spin` (the engine runs what it has),
/// `serve` (the pages' loads are answered), `messages` (the game's words), `write` (the host's
/// words to the game), `paint` (the engine draws the picture), `read` (it is read back and
/// handed to the game) and `rest` (the pause between two turns).
pub const PHASES: [&str; 8] = [
    "start", "spin", "serve", "messages", "write", "paint", "read", "rest",
];

/// From the game to the host.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ToHost {
    /// Show `resource`'s page: `index` is its list of files and the sites it may reach
    /// (`romevi_session::nui::UiIndex`). Its files are asked for with
    /// [`FromHost::Read`]. `server` names the server it comes from (letters and digits): the
    /// page's address, so its storage, is its own for each server and resource.
    Page {
        resource: String,
        version: String,
        server: String,
        index: Value,
    },
    /// The file [`FromHost::Read`] asked for: its `size` bytes follow this line. `None`: the
    /// page has no such file.
    File { id: u64, size: Option<u64> },
    /// The resource stopped: its page goes, and its views.
    Unload { resource: String },
    /// A message to `resource`'s page: the one over the screen, or with `view`, the page of that
    /// view.
    Message {
        resource: String,
        data: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<u32>,
    },
    /// Show `page` (one of the `dui_pages` of `resource`'s index) in a view of its own: a page
    /// drawn into the world (a DUI), `width` x `height` pixels, painted at most `fps` times a
    /// second, over an opaque black background unless `transparent`. `view` is its number (1 or
    /// more; the screen's pages have none) and the page's `Nui.dui`; `frame` is the number of the
    /// handle of its picture's memory in the host (`shm::Shared::create_sized`), which the game
    /// put there. The same number again replaces the view. A view of a resource whose page the
    /// host was not given yet waits for it. `turned`: the page lies on its side in the picture, as
    /// wide as the picture is tall (an app for a phone held sideways).
    View {
        view: u32,
        resource: String,
        page: String,
        width: u32,
        height: u32,
        transparent: bool,
        fps: u32,
        frame: u64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        turned: bool,
    },
    /// A button of the phone was pressed, for the page of view `view`.
    Press { view: u32, press: Press },
    /// The view goes (its page and its picture's memory).
    ViewClose { view: u32 },
    /// `Nui.SetFocus`: the resource's page is given the keyboard (`focus`), the mouse (`cursor`)
    /// or both; neither gives them back.
    Focus {
        resource: String,
        focus: bool,
        cursor: bool,
    },
    /// The page of view `view` is given the player's keyboard, and with `cursor` the mouse, or
    /// gives them back. While it has them, every word of the mouse and the keys below is that
    /// page's, in its own pixels, and none is the screen's pages'. One view has them at a time.
    ViewFocus {
        view: u32,
        focus: bool,
        cursor: bool,
    },
    /// Whether the page of view `view` can be seen now: on a surface in sight, on a screen of the
    /// game's own, or with the player's hands on it. A view nobody sees is painted about once a
    /// second, and as often as its `fps` again as soon as it is seen. A view starts seen. Said only
    /// to a host that understands it ([`FromHost::Alive`]'s `views_seen`): an older one ends on a
    /// word it does not know.
    ViewSeen { view: u32, seen: bool },
    /// The server's answer to a callback.
    Reply { id: u64, status: u16, body: Value },
    /// The game's picture is this large now.
    Resize { width: u32, height: u32 },
    /// The pages' sound: a volume from 0 to 1, and whether it is muted ([`crate::audio`]).
    Audio { volume: f32, muted: bool },
    /// The game is recorded with sound: the pages' goes into the memory (`sound::Memory`) with this
    /// handle in the host, which the game put there. `None`: not any more.
    Sound { memory: Option<u64> },
    /// The mouse is here.
    MouseMove { x: f32, y: f32 },
    /// The mouse is on the view's page no more: nothing on it is pointed at.
    MouseLeave,
    /// A mouse button (0 left, 1 middle, 2 right) went down or up.
    MouseButton { button: u8, down: bool },
    /// The wheel turned, in pixels.
    Wheel { delta: f32 },
    /// A key (Windows virtual key) went down or up; `text` is what it types, if anything.
    Key {
        key: u32,
        down: bool,
        text: Option<String>,
    },
    /// The game presents a frame, a generated one or its own. Said while the host wants to hear of
    /// them (`shm::Shared::want_frames`), with the time it did (`shm::clock`).
    Frame { at: u64 },
    /// The game is closing.
    Quit,
}

/// From the host to the game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum FromHost {
    /// The host runs: said every second by a thread of its own, with how long ago its main loop
    /// last finished a turn (`turned_ms`) and which step of a turn it is in (`phase`, one of
    /// [`PHASES`]; `start` until its first turn is done). The game tells from them a host that gets no
    /// processor time (no word at all) from one whose loop is stuck (words, but an old turn).
    /// An older host says neither: then the word itself is its loop's turn. `views_seen`: the
    /// host understands [`ToHost::ViewSeen`] (an older host does not say it, and is not told).
    Alive {
        #[serde(default)]
        turned_ms: u64,
        #[serde(default)]
        phase: String,
        #[serde(default)]
        views_seen: bool,
    },
    /// A page loads one of its files: answer with [`ToHost::File`].
    Read {
        id: u64,
        resource: String,
        path: String,
    },
    /// `resource`'s page stopped answering (its script runs without end): the host has to be
    /// ended to stop it, and started again without it. With `view`: the page of that view.
    Hung {
        resource: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<u32>,
    },
    /// A page called `fetch('https://<resource>/<name>')`; answer with [`ToHost::Reply`]. With
    /// `view`: the page of that view called.
    Callback {
        resource: String,
        name: String,
        id: u64,
        body: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<u32>,
    },
    /// Something worth the game's log (a page's script error, a page that did not load).
    Log { text: String },
}

/// Write `message` as one line.
pub fn write<T: Serialize>(output: &mut impl Write, message: &T) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(message).map_err(std::io::Error::other)?;
    if line.len() > MAX_LINE {
        return Err(std::io::Error::other("message too long"));
    }
    line.push(b'\n');
    output.write_all(&line)?;
    output.flush()
}

/// Write the bytes that follow a [`ToHost::File`] line.
pub fn write_bytes(output: &mut impl Write, bytes: &[u8]) -> std::io::Result<()> {
    output.write_all(bytes)?;
    output.flush()
}

/// Read the `size` bytes that follow a [`ToHost::File`] line (at most a page's largest file).
pub fn read_bytes(input: &mut impl BufRead, size: u64) -> std::io::Result<Vec<u8>> {
    if size > romevi_session::nui::MAX_FILE as u64 {
        return Err(std::io::Error::other("file too large"));
    }
    let mut bytes = vec![0; size as usize];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Read one line as a message; `None` at the end of the connection.
pub fn read<T: for<'a> Deserialize<'a>>(input: &mut impl BufRead) -> std::io::Result<Option<T>> {
    let mut line = Vec::new();
    let mut limited = std::io::Read::take(&mut *input, MAX_LINE as u64 + 1);
    limited.read_until(b'\n', &mut line)?;
    if line.is_empty() {
        return Ok(None);
    }
    if line.last() != Some(&b'\n') {
        return Err(std::io::Error::other("line too long or cut short"));
    }
    serde_json::from_slice(&line)
        .map(Some)
        .map_err(std::io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn messages_round_trip_a_line_each() {
        let sent = [
            ToHost::Message {
                resource: "hud".into(),
                data: json!({"action": "open\n", "n": 1}),
                view: None,
            },
            ToHost::Message {
                resource: "hud".into(),
                data: json!({"clock": "12:00"}),
                view: Some(3),
            },
            ToHost::View {
                view: 3,
                resource: "hud".into(),
                page: "ui/screen.html".into(),
                width: 1280,
                height: 720,
                transparent: false,
                fps: 30,
                frame: 0x1a4,
                turned: true,
            },
            ToHost::ViewClose { view: 3 },
            ToHost::ViewSeen {
                view: 3,
                seen: false,
            },
            ToHost::Focus {
                resource: "hud".into(),
                focus: true,
                cursor: true,
            },
            ToHost::Key {
                key: 65,
                down: true,
                text: Some("a".into()),
            },
            ToHost::Audio {
                volume: 0.5,
                muted: true,
            },
            ToHost::Quit,
        ];
        let mut wire = Vec::new();
        for message in &sent {
            write(&mut wire, message).unwrap();
        }
        assert_eq!(wire.iter().filter(|b| **b == b'\n').count(), sent.len());
        // A file: its line, then its bytes as they are (new lines and all).
        write(
            &mut wire,
            &ToHost::File {
                id: 7,
                size: Some(3),
            },
        )
        .unwrap();
        write_bytes(&mut wire, b"a\nb").unwrap();
        write(&mut wire, &ToHost::Quit).unwrap();
        let mut input = std::io::BufReader::new(wire.as_slice());
        for message in &sent {
            assert_eq!(read::<ToHost>(&mut input).unwrap().as_ref(), Some(message));
        }
        assert_eq!(
            read::<ToHost>(&mut input).unwrap(),
            Some(ToHost::File {
                id: 7,
                size: Some(3)
            })
        );
        assert_eq!(read_bytes(&mut input, 3).unwrap(), b"a\nb");
        assert_eq!(read::<ToHost>(&mut input).unwrap(), Some(ToHost::Quit));
        assert!(read::<ToHost>(&mut input).unwrap().is_none());
        let mut huge = std::io::BufReader::new(&b""[..]);
        assert!(read_bytes(&mut huge, u64::MAX).is_err());
        let mut bad = std::io::BufReader::new(&b"{\"t\":\"format_disk\"}\n"[..]);
        assert!(read::<ToHost>(&mut bad).is_err());
    }

    #[test]
    fn alive_says_the_loop_s_age_and_step_and_an_older_host_s_word_still_reads() {
        let alive = FromHost::Alive {
            turned_ms: 4200,
            phase: "paint".into(),
            views_seen: true,
        };
        let mut wire = Vec::new();
        write(&mut wire, &alive).unwrap();
        // An older host says only that it is alive.
        wire.extend_from_slice(b"{\"t\":\"alive\"}\n");
        let mut input = std::io::BufReader::new(wire.as_slice());
        assert_eq!(read::<FromHost>(&mut input).unwrap(), Some(alive));
        assert_eq!(
            read::<FromHost>(&mut input).unwrap(),
            Some(FromHost::Alive {
                turned_ms: 0,
                phase: String::new(),
                views_seen: false,
            })
        );
        assert!(PHASES.contains(&"start") && PHASES.contains(&"read"));
    }

    #[test]
    fn a_host_that_does_not_say_it_hears_of_views_seen_is_not_told_of_them() {
        // A host from before the word: its age and step, nothing of views seen.
        let older = b"{\"t\":\"alive\",\"turned_ms\":12,\"phase\":\"rest\"}\n";
        let mut input = std::io::BufReader::new(&older[..]);
        assert_eq!(
            read::<FromHost>(&mut input).unwrap(),
            Some(FromHost::Alive {
                turned_ms: 12,
                phase: "rest".into(),
                views_seen: false,
            })
        );
        // And the word itself is one such a host would end on.
        let mut wire = Vec::new();
        write(
            &mut wire,
            &ToHost::ViewSeen {
                view: 2,
                seen: true,
            },
        )
        .unwrap();
        assert_eq!(wire, b"{\"t\":\"view_seen\",\"view\":2,\"seen\":true}\n");
    }

    #[test]
    fn words_without_a_view_read_as_before_and_with_one_carry_it() {
        // An older game's message and an older host's callback and hung page: no view.
        let older = b"{\"t\":\"message\",\"resource\":\"hud\",\"data\":1}\n\
            {\"t\":\"callback\",\"resource\":\"hud\",\"name\":\"x\",\"id\":2,\"body\":null}\n\
            {\"t\":\"hung\",\"resource\":\"hud\"}\n";
        let mut input = std::io::BufReader::new(&older[..]);
        assert_eq!(
            read::<ToHost>(&mut input).unwrap(),
            Some(ToHost::Message {
                resource: "hud".into(),
                data: json!(1),
                view: None
            })
        );
        assert!(matches!(
            read::<FromHost>(&mut input).unwrap(),
            Some(FromHost::Callback { view: None, .. })
        ));
        assert!(matches!(
            read::<FromHost>(&mut input).unwrap(),
            Some(FromHost::Hung { view: None, .. })
        ));
        // A word for the screen is written as before: no `view` in it.
        let mut wire = Vec::new();
        write(
            &mut wire,
            &FromHost::Hung {
                resource: "hud".into(),
                view: None,
            },
        )
        .unwrap();
        assert_eq!(wire, b"{\"t\":\"hung\",\"resource\":\"hud\"}\n");
        let mut wire = Vec::new();
        let called = FromHost::Callback {
            resource: "hud".into(),
            name: "vote".into(),
            id: 5,
            body: json!({"yes": true}),
            view: Some(7),
        };
        write(&mut wire, &called).unwrap();
        let mut input = std::io::BufReader::new(wire.as_slice());
        assert_eq!(read::<FromHost>(&mut input).unwrap(), Some(called));
    }
}
