// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's answer to taking a seat (`JOIN`) or taking it back (`RESUME`), and the lines
//! that come before it while a resource holds a connecting player (`HELD`).

use crate::validate::check_token;
use crate::{Error, PlayerId, parse_field, text};
use std::time::Duration;

/// How often the server writes `HELD` while a player stays held with nothing new to show: it
/// keeps the stream alive, and a write that fails tells the server the game left.
pub const HELD_EVERY: Duration = Duration::from_secs(5);

/// The longest message a held player is shown, in bytes.
pub const MAX_HELD_MESSAGE: usize = 128;

/// A held player's bar on the wire: thousandths, 0 to this.
const PROGRESS_STEPS: f32 = 1000.0;

/// What stands on `HELD` for "no bar".
const NO_BAR: &str = "-";

/// What the server shows a player a resource holds while they connect.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    /// The resource's words; empty for the framework's own ("Connecting to the server...").
    pub message: String,
    /// How far along, 0 to 1; none for no bar.
    pub progress: Option<f32>,
}

/// One line of the server's answer to `JOIN`: a hold's message, or the seat.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Held(Held),
    Joined(PlayerId, String),
}

/// `HELD <progress> <message>`: progress in thousandths or `-`, the message (escaped,
/// [`text::escape`]) to the line's end, cleaned and cut to [`MAX_HELD_MESSAGE`] first.
pub fn held_line(held: &Held) -> String {
    let progress = held.progress.map_or(NO_BAR.to_owned(), |progress| {
        ((progress.clamp(0.0, 1.0) * PROGRESS_STEPS).round() as u16).to_string()
    });
    let message = text::shown(&held.message, MAX_HELD_MESSAGE);
    format!("HELD {progress} {}", text::escape(&message))
}

/// One line the server answers `JOIN` with: `HELD ...` (as many as it takes), then `JOINED`
/// or `ERROR`.
pub fn parse_answer(frame: &str) -> Result<Answer, Error> {
    let Some(rest) = frame.strip_prefix("HELD ") else {
        return parse_joined(frame).map(|(id, token)| Answer::Joined(id, token));
    };
    let (progress, message) = rest.split_once(' ').unwrap_or((rest, ""));
    let progress = match progress {
        NO_BAR => None,
        steps => {
            let steps: u16 = parse_field(Some(steps))?;
            Some((f32::from(steps) / PROGRESS_STEPS).min(1.0))
        }
    };
    let message = text::unescape(message).ok_or(Error::BadFrame)?;
    Ok(Answer::Held(Held {
        message: text::shown(&message, MAX_HELD_MESSAGE),
        progress,
    }))
}

/// The server's answer to `JOIN` or `RESUME`: `JOINED <id> <token>`, or the `ERROR` that
/// refuses the seat (with its text, [`Error::from_answer`]).
pub fn parse_joined(frame: &str) -> Result<(PlayerId, String), Error> {
    if let Some(rest) = frame.strip_prefix("ERROR ") {
        return Err(Error::from_answer(rest));
    }
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("ERROR") => Err(Error::BadFrame),
        Some("JOINED") => {
            let id = PlayerId::new(parse_field(fields.next())?);
            let token = fields.next().ok_or(Error::BadFrame)?;
            check_token(token)?;
            if fields.next().is_some() {
                return Err(Error::BadFrame);
            }
            Ok((id, token.to_owned()))
        }
        _ => Err(Error::BadFrame),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joined_carries_an_opaque_token() {
        let token = "0123456789abcdef0123456789ABCDEF";
        let (id, kept) = parse_joined(&format!("JOINED 7 {token}")).unwrap();
        assert_eq!((id, kept.as_str()), (PlayerId::new(7), token));
        // Whatever word the server picks is sent back as it is.
        let (_, kept) = parse_joined("JOINED 7 some_Token-2").unwrap();
        assert_eq!(kept, "some_Token-2");
        for bad in [
            "JOINED 7".to_string(),
            "JOINED 7 a/b".to_string(),
            format!("JOINED 7 {}", "a".repeat(65)),
            format!("JOINED 7 {token} extra"),
            "JOINED x token".to_string(),
            "WELCOME 7 token".to_string(),
            String::new(),
        ] {
            assert!(matches!(parse_joined(&bad), Err(Error::BadFrame)), "{bad}");
        }
        assert!(matches!(parse_joined("ERROR full"), Err(Error::Full)));
        assert!(matches!(
            parse_joined("ERROR host-present"),
            Err(Error::BadFrame)
        ));
        assert!(matches!(parse_joined("ERROR"), Err(Error::BadFrame)));
        assert!(matches!(
            parse_joined("ERROR refused Not on the list"),
            Err(Error::Refused(text)) if text == "Not on the list"
        ));
        assert_eq!(PlayerId::new(42).to_string(), "42");
        assert_eq!(PlayerId::new(42).get(), 42);
    }

    #[test]
    fn held_lines_carry_a_message_and_a_bar() {
        let held = Held {
            message: "Position 3 of 12".into(),
            progress: Some(0.25),
        };
        let line = held_line(&held);
        assert_eq!(line, "HELD 250 Position 3 of 12");
        assert_eq!(parse_answer(&line).unwrap(), Answer::Held(held));
        let plain = Held {
            message: String::new(),
            progress: None,
        };
        assert_eq!(held_line(&plain), "HELD - ");
        assert_eq!(parse_answer("HELD - ").unwrap(), Answer::Held(plain));
        assert_eq!(
            parse_answer("HELD -").unwrap(),
            Answer::Held(Held {
                message: String::new(),
                progress: None
            })
        );
        // Out of range on the way out is clamped; too long is cut; a line break is a space.
        let wild = Held {
            message: format!("a\nb{}", "x".repeat(200)),
            progress: Some(7.0),
        };
        let Answer::Held(back) = parse_answer(&held_line(&wild)).unwrap() else {
            panic!("held");
        };
        assert_eq!(back.progress, Some(1.0));
        assert_eq!(back.message.len(), MAX_HELD_MESSAGE);
        assert!(back.message.starts_with("a b"));
        let token = "0123456789abcdef0123456789ABCDEF";
        assert_eq!(
            parse_answer(&format!("JOINED 4 {token}")).unwrap(),
            Answer::Joined(PlayerId::new(4), token.to_owned())
        );
        for bad in ["HELD x hi", "HELD 1001x", "HELD 10 %G1"] {
            assert!(matches!(parse_answer(bad), Err(Error::BadFrame)), "{bad}");
        }
        assert!(matches!(parse_answer("ERROR full"), Err(Error::Full)));
    }
}
