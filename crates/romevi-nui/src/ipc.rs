//! What the game and the NUI host tell each other: JSON, a line each, over a loopback socket
//! the game listens on. The host's first line is [`FromHost::Hello`] with the token the game
//! started it with; a connection that says anything else is closed.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufRead, Write};

/// The longest line: a server's message to a page (a packet) with room for its wrapping.
pub const MAX_LINE: usize = 2 * 1024 * 1024;

/// From the game to the host.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ToHost {
    /// Show `resource`'s page: its files are under `root`, each named by its hash, and
    /// `index` is the page's list of files (`romevi_session::resource::ui::UiIndex`).
    Page {
        resource: String,
        version: String,
        root: String,
        index: Value,
    },
    /// The resource stopped: its page goes.
    Unload { resource: String },
    /// `SendNUIMessage`.
    Message { resource: String, data: Value },
    /// `SetNuiFocus`.
    Focus {
        resource: String,
        focus: bool,
        cursor: bool,
    },
    /// The server's answer to a callback.
    Reply { id: u64, status: u16, body: Value },
    /// The game's picture is this large now.
    Resize { width: u32, height: u32 },
    /// The pages' sound: a volume from 0 to 1, and whether it is muted ([`crate::audio`]).
    Audio { volume: f32, muted: bool },
    /// The mouse is here.
    MouseMove { x: f32, y: f32 },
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
    /// The game is closing.
    Quit,
}

/// From the host to the game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum FromHost {
    Hello {
        token: String,
    },
    /// A page called `fetch('https://<resource>/<name>')`; answer with [`ToHost::Reply`].
    Callback {
        resource: String,
        name: String,
        id: u64,
        body: Value,
    },
    /// Something worth the game's log (a page's script error, a page that did not load).
    Log {
        text: String,
    },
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
        let mut input = std::io::BufReader::new(wire.as_slice());
        for message in &sent {
            assert_eq!(read::<ToHost>(&mut input).unwrap().as_ref(), Some(message));
        }
        assert!(read::<ToHost>(&mut input).unwrap().is_none());
        let mut bad = std::io::BufReader::new(&b"{\"t\":\"format_disk\"}\n"[..]);
        assert!(read::<ToHost>(&mut bad).is_err());
    }
}
