// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where a state's warnings go: Pluto's compile warnings and a script's `warn(...)`. A server
//! resource prints them as `warning:` lines (`output.rs` gives the sink); a player's game has no
//! sink and drops them (the server compiled the same text first and printed them).
use std::collections::BTreeSet;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

/// The tag Pluto ends a keyword-used-as-a-name warning with.
const NON_PORTABLE_NAME: &str = "[non-portable-name]";
/// How the chunk names of the API's own files start.
const API_CHUNKS: &str = "api/";
/// What follows that warning in default mode.
pub(crate) const KEYWORD_HINT: &str = "rename it, or put compatible_mode 'on' in the manifest";

/// Where one finished warning goes.
pub type Sink = Box<dyn Fn(String) + Send>;

/// A state's warnings: pieces joined into lines, filtered, then handed to the sink.
pub(crate) struct Warnings {
    /// The state is in compatible mode: the keyword warning means nothing there.
    compatible: bool,
    /// Set while candidates are compiled to find an in-game function's text.
    quiet: AtomicBool,
    /// The warnings shown so far.
    count: AtomicUsize,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    /// The pieces of a warning that is not finished yet.
    partial: String,
    /// The keyword warnings shown already, by file and word: each is shown once.
    seen: BTreeSet<(String, String)>,
    sink: Option<Sink>,
}

impl Warnings {
    pub(crate) fn new(compatible: bool) -> Self {
        Self {
            compatible,
            quiet: AtomicBool::new(false),
            count: AtomicUsize::new(0),
            inner: Mutex::default(),
        }
    }

    /// The warnings of the sandbox whose state `lua` is.
    pub(crate) fn of(lua: &mlua::Lua) -> Arc<Self> {
        lua.app_data_ref::<Arc<Self>>()
            .map_or_else(|| Arc::new(Self::new(false)), |own| Arc::clone(&own))
    }

    pub(crate) fn set_sink(&self, sink: Sink) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.sink = Some(sink);
        }
    }

    /// The keywords `file` uses as names, as Pluto warned of them.
    pub(crate) fn keywords_as_names(&self, file: &str) -> Vec<String> {
        let Ok(inner) = self.inner.lock() else {
            return Vec::new();
        };
        let of_file = inner.seen.iter().filter(|(seen, _)| seen == file);
        of_file.map(|(_, word)| word.clone()).collect()
    }

    /// How many warnings were shown.
    pub(crate) fn count(&self) -> usize {
        self.count.load(Ordering::Relaxed)
    }

    /// `warnings` more were shown, not all of them Pluto's.
    pub(crate) fn add(&self, warnings: usize) {
        self.count.fetch_add(warnings, Ordering::Relaxed);
    }

    /// While `quiet`, every warning is dropped.
    pub(crate) fn set_quiet(&self, quiet: bool) {
        self.quiet.store(quiet, Ordering::Relaxed);
    }

    /// One piece of a warning, as Lua hands it over; `more` while the warning goes on.
    pub(crate) fn piece(&self, text: &str, more: bool) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        inner.partial.push_str(text);
        if more {
            return;
        }
        let line = std::mem::take(&mut inner.partial);
        // `@on`, `@off`: Lua's control messages, not warnings.
        // A warning about the API's own files is not for a resource's author: `romevi-api`'s
        // corpus test holds those.
        if line.starts_with('@')
            || line.starts_with(API_CHUNKS)
            || self.quiet.load(Ordering::Relaxed)
        {
            return;
        }
        let Some(line) = self.shown(&mut inner, line) else {
            return;
        };
        self.add(1);
        if let Some(sink) = &inner.sink {
            sink(line);
        }
    }

    /// The line to show for `line`, or none: the keyword warning is dropped in compatible mode,
    /// and shown once per word and file, with the hint, in default mode.
    fn shown(&self, inner: &mut Inner, line: String) -> Option<String> {
        if !line.contains(NON_PORTABLE_NAME) {
            return Some(line);
        }
        if self.compatible {
            return None;
        }
        let file = line.split(':').next().unwrap_or_default().to_owned();
        let word = line.split('\'').nth(1).unwrap_or_default().to_owned();
        if !inner.seen.insert((file, word)) {
            return None;
        }
        Some(format!("{line}; {KEYWORD_HINT}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collected(compatible: bool) -> (Warnings, Arc<Mutex<Vec<String>>>) {
        let warnings = Warnings::new(compatible);
        let lines = Arc::new(Mutex::new(Vec::new()));
        let into = Arc::clone(&lines);
        warnings.set_sink(Box::new(move |line| into.lock().unwrap().push(line)));
        (warnings, lines)
    }

    #[test]
    fn pieces_join_and_the_keyword_warning_shows_once_per_word_and_file() {
        let (warnings, lines) = collected(false);
        warnings.piece("hud/server.pluto:1: 'class' is a non-portable name ", true);
        warnings.piece("[non-portable-name]", false);
        warnings.piece(
            "hud/server.pluto:4: 'class' is a non-portable name [non-portable-name]",
            false,
        );
        warnings.piece(
            "hud/server.pluto:5: 'new' is a non-portable name [non-portable-name]",
            false,
        );
        warnings.piece("@on", false);
        warnings.piece(
            "api/a.lua:1: 'new' is a non-portable name [non-portable-name]",
            false,
        );
        warnings.piece("plain", false);
        warnings.set_quiet(true);
        warnings.piece("dropped", false);
        assert_eq!(warnings.count(), 3);
        assert_eq!(
            *lines.lock().unwrap(),
            [
                format!(
                    "hud/server.pluto:1: 'class' is a non-portable name [non-portable-name]; {KEYWORD_HINT}"
                ),
                format!(
                    "hud/server.pluto:5: 'new' is a non-portable name [non-portable-name]; {KEYWORD_HINT}"
                ),
                "plain".to_owned(),
            ]
        );
    }

    #[test]
    fn compatible_mode_drops_the_keyword_warning_only() {
        let (warnings, lines) = collected(true);
        warnings.piece(
            "a.pluto:1: 'class' is a non-portable name [non-portable-name]",
            false,
        );
        warnings.piece("a.pluto:2: too many arguments [excessive-arguments]", false);
        assert_eq!(
            *lines.lock().unwrap(),
            ["a.pluto:2: too many arguments [excessive-arguments]"]
        );
    }
}
