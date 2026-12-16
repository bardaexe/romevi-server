// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's natives in `framework.log`, a few hundred a minute.

use std::sync::Mutex;
use std::time::Instant;

use serde_json::Value;

/// The server's natives in `framework.log`: each call with who asked and what it gave, so a
/// session leaves a trace of them as of the natives its in-game functions run. At most
/// [`Trace::PER_MINUTE`] lines a minute, then one line saying how many were left out.
pub(super) struct Trace {
    window: Mutex<(Option<Instant>, usize)>,
}

pub(super) static TRACE: Trace = Trace {
    window: Mutex::new((None, 0)),
};

impl Trace {
    const PER_MINUTE: usize = 240;
    /// The window [`Self::PER_MINUTE`] counts in.
    const WINDOW: std::time::Duration = std::time::Duration::from_secs(60);
    /// The longest results shown, in characters.
    const RESULT_CHARS: usize = 300;

    /// The line for one call at `now`, if there is room for it this minute.
    pub(super) fn note(
        &self,
        now: Instant,
        resource: &str,
        id: u64,
        call: &str,
        outcome: &Result<Vec<Value>, String>,
    ) -> Option<String> {
        let mut window = self.window.lock().ok()?;
        let mut left_out = String::new();
        match window.0 {
            Some(start) if now.duration_since(start) < Self::WINDOW => {}
            _ => {
                if window.1 > Self::PER_MINUTE {
                    left_out = format!(
                        " ({} more of the server's native calls in the minute before were not written here)",
                        window.1 - Self::PER_MINUTE
                    );
                }
                *window = (Some(now), 0);
            }
        }
        window.1 += 1;
        if window.1 > Self::PER_MINUTE {
            return None;
        }
        let awaited = if id == 0 { "" } else { ", awaited" };
        let gave = match outcome {
            Ok(results) => {
                let results = Value::Array(results.clone()).to_string();
                if results.chars().count() > Self::RESULT_CHARS {
                    format!(
                        "{}…",
                        results.chars().take(Self::RESULT_CHARS).collect::<String>()
                    )
                } else {
                    results
                }
            }
            Err(why) => format!("refused: {why}"),
        };
        Some(format!(
            "the server ran {call} for {resource}{awaited} -> {gave}{left_out}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::natives::described;
    use romevi_session::natives;
    use serde_json::json;

    #[test]
    fn the_server_s_natives_are_written_to_the_log_a_few_hundred_a_minute() {
        let trace = Trace {
            window: Mutex::new((None, 0)),
        };
        let start = Instant::now();
        let native = natives::table().find("GET_ENTITY_MODEL").unwrap();
        let call = described(native, &[json!("000200036B21763C863DA74A99E65474")]);
        let line = trace
            .note(
                start,
                "clothing-probe",
                7,
                &call,
                &Ok(vec![json!(7715711471892928598u64)]),
            )
            .unwrap();
        assert_eq!(
            line,
            "the server ran GET_ENTITY_MODEL(entity = \"000200036B21763C863DA74A99E65474\") for \
             clothing-probe, awaited -> [7715711471892928598]"
        );
        let refused = trace
            .note(
                start,
                "hud",
                0,
                "X(…)",
                &Err("this game build has no such native".into()),
            )
            .unwrap();
        assert!(refused.ends_with("for hud -> refused: this game build has no such native"));
        for _ in 2..Trace::PER_MINUTE {
            assert!(trace.note(start, "hud", 0, "X()", &Ok(vec![])).is_some());
        }
        assert!(trace.note(start, "hud", 0, "X()", &Ok(vec![])).is_none());
        assert!(trace.note(start, "hud", 0, "X()", &Ok(vec![])).is_none());
        // A minute on: written again, saying how many were left out.
        let later = start + std::time::Duration::from_secs(61);
        let line = trace.note(later, "hud", 0, "X()", &Ok(vec![])).unwrap();
        assert!(
            line.ends_with(
                "(2 more of the server's native calls in the minute before were not written here)"
            ),
            "{line}"
        );
    }
}
