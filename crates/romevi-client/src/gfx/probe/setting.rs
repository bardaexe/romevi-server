// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What `ROMEVI_GFX_PROBE` asks for: a movie file or a built-in movie by name, then options
//! separated by commas.
//!
//! - `<path to a .gfx or .swf file>` or `name:<built-in movie>` (`name:generic_movie`);
//! - `cycle`: the movie is made and deleted again every [`CYCLE_SECONDS`];
//! - `order=<n>`: its place among the game's screen movies (default [`DEFAULT_ORDER`]; the dump
//!   had the game's at 0, 1, 2, 10000 and 1000000 and above);
//! - `rect=<x>:<y>:<width>:<height>`: where on the screen, parts of it (default the lower right,
//!   [`DEFAULT_RECT`]).
//!
//! Anything else is ignored, with a warning.

/// The environment variable the probe reads. Never set by the launcher.
pub const ENV: &str = "ROMEVI_GFX_PROBE";
/// The probe's movie is made and deleted every this many seconds with `cycle`.
pub const CYCLE_SECONDS: u64 = 5;
/// Just after the game's lowest screen movies (orders 0 to 2 in the dump).
pub const DEFAULT_ORDER: i32 = 3;
/// The lower right of the screen.
pub const DEFAULT_RECT: [f32; 4] = [0.7, 0.7, 0.28, 0.28];

/// Where the movie comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    File(std::path::PathBuf),
    Builtin(String),
}

/// What the variable asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    pub source: Source,
    pub cycle: bool,
    pub order: i32,
    pub rect: [f32; 4],
    /// Words that meant nothing, for the log.
    pub ignored: Vec<String>,
}

/// Read the variable's value; none when it names no movie.
pub fn parse(value: &str) -> Option<Probe> {
    let mut words = value.split(',').map(str::trim);
    let first = words.next().filter(|word| !word.is_empty())?;
    let source = match first.strip_prefix("name:") {
        Some(name) if !name.is_empty() => Source::Builtin(name.to_owned()),
        Some(_) => return None,
        None => Source::File(first.into()),
    };
    let mut probe = Probe {
        source,
        cycle: false,
        order: DEFAULT_ORDER,
        rect: DEFAULT_RECT,
        ignored: Vec::new(),
    };
    for word in words.filter(|word| !word.is_empty()) {
        if word.eq_ignore_ascii_case("cycle") {
            probe.cycle = true;
        } else if let Some(order) = word.strip_prefix("order=").and_then(|n| n.parse().ok()) {
            probe.order = order;
        } else if let Some(rect) = word.strip_prefix("rect=").and_then(rect) {
            probe.rect = rect;
        } else {
            probe.ignored.push(word.to_owned());
        }
    }
    Some(probe)
}

fn rect(text: &str) -> Option<[f32; 4]> {
    let parts: Vec<f32> = text
        .split(':')
        .map(|part| part.trim().parse::<f32>().ok())
        .collect::<Option<_>>()?;
    let rect: [f32; 4] = parts.try_into().ok()?;
    rect.iter()
        .all(|part| (0.0..=1.0).contains(part))
        .then_some(rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_alone_takes_the_defaults() {
        let probe = parse(r"C:\probe\plain.gfx").unwrap();
        assert_eq!(probe.source, Source::File(r"C:\probe\plain.gfx".into()));
        assert!(!probe.cycle);
        assert_eq!(probe.order, DEFAULT_ORDER);
        assert_eq!(probe.rect, DEFAULT_RECT);
    }

    #[test]
    fn options_follow_the_movie() {
        let probe = parse("plain.gfx, cycle,order=10001, rect=0:0:0.5:0.5, loud").unwrap();
        assert!(probe.cycle);
        assert_eq!(probe.order, 10001);
        assert_eq!(probe.rect, [0.0, 0.0, 0.5, 0.5]);
        assert_eq!(probe.ignored, ["loud"]);
    }

    #[test]
    fn a_built_in_movie_is_named() {
        let probe = parse("name:generic_movie").unwrap();
        assert_eq!(probe.source, Source::Builtin("generic_movie".into()));
        assert!(parse("name:").is_none());
        assert!(parse("").is_none());
        assert!(parse(" ,cycle").is_none());
    }

    #[test]
    fn a_rectangle_off_the_screen_is_ignored() {
        let probe = parse("plain.gfx,rect=0:0:2:1,order=x").unwrap();
        assert_eq!(probe.rect, DEFAULT_RECT);
        assert_eq!(probe.order, DEFAULT_ORDER);
        assert_eq!(probe.ignored, ["rect=0:0:2:1", "order=x"]);
    }
}
