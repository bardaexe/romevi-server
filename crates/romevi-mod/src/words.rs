// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the player reads of ROME VI while it is not in the game yet: two short lines.

#[cfg(feature = "updater")]
use crate::feed::Why;
#[cfg(feature = "updater")]
use crate::install::Step;

/// What the notice shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Words {
    pub title: String,
    pub line: String,
    /// The bar, in percent; none without one.
    pub percent: Option<u32>,
}

/// A whole, in percent.
pub const WHOLE: u32 = 100;
#[cfg(feature = "updater")]
const MEGABYTE: u64 = 1_000_000;

fn words(title: &str, line: impl Into<String>) -> Words {
    Words {
        title: title.to_owned(),
        line: line.into(),
        percent: None,
    }
}

#[cfg(feature = "updater")]
pub fn progress(step: Step) -> Words {
    let Step::Downloading { done, size } = step else {
        return words("ROME VI is being installed", "Almost done.");
    };
    let percent = done.saturating_mul(u64::from(WHOLE)) / size.max(1);
    let (done, size) = (done / MEGABYTE, size.div_ceil(MEGABYTE));
    Words {
        percent: u32::try_from(percent).ok(),
        ..words(
            "ROME VI is being downloaded",
            format!("{done} of {size} MB. You can play meanwhile."),
        )
    }
}

#[cfg(feature = "updater")]
/// `first`: nothing was installed before.
pub fn done(first: bool) -> Words {
    if first {
        words(
            "ROME VI is installed",
            "Restart the game once, then press Home.",
        )
    } else {
        words("ROME VI was repaired", "Restart the game once.")
    }
}

#[cfg(feature = "updater")]
/// Between two tries.
pub fn waiting() -> Words {
    words(
        "ROME VI is not installed yet",
        "No connection to romevi.net. It tries again by itself.",
    )
}

/// What the player does about ROME VI's own files when they are what is wrong.
#[cfg(feature = "updater")]
const REPAIRED: &str = "Start it once without joining: ROME VI repairs itself. Then join again.";
#[cfg(not(feature = "updater"))]
const REPAIRED: &str = "Install ROME VI again in Vice Mods, then join again.";

/// A game that was started to join a server closes again. `files`: ROME VI's own files are what is wrong.
pub fn not_joined(files: bool) -> Words {
    let line = if files {
        format!("Some of ROME VI's files are missing or damaged. The game closes now. {REPAIRED}")
    } else {
        "ROME VI could not start in the game. The game closes now. Try to join again.".to_owned()
    };
    words("ROME VI could not join the server", line)
}

/// Nothing of the package may be loaded.
#[cfg(not(feature = "updater"))]
pub fn damaged() -> Words {
    words(
        "ROME VI is not in this game",
        "Some of its files are missing or damaged. Install ROME VI again in Vice Mods.",
    )
}

#[cfg(feature = "updater")]
pub fn none_yet() -> Words {
    words(
        "ROME VI was not installed",
        "There is no version to download yet.",
    )
}

#[cfg(feature = "updater")]
pub fn failed(why: &Why) -> Words {
    let line = match why {
        Why::Offline(_) => "No connection to romevi.net. The next start tries again.",
        Why::Lost => "The connection was lost. The next start goes on.",
        Why::DiskFull => "The disk is full. Free some space, then start again.",
        Why::NotSigned(_) | Why::Elsewhere => {
            "The download was not right. The next start tries again."
        }
        Why::Refused(_) | Why::Answer => "romevi.net has a problem. The next start tries again.",
        Why::Disk(_) => "Its files could not be written. The next start tries again.",
    };
    words("ROME VI was not installed", line)
}

#[cfg(all(test, feature = "updater"))]
mod tests {
    use super::*;

    #[test]
    fn progress_is_told_in_megabytes_and_percent() {
        let step = |done, size| progress(Step::Downloading { done, size });
        let half = step(60_000_000, 120_000_000);
        assert_eq!(half.percent, Some(50));
        assert_eq!(half.line, "60 of 120 MB. You can play meanwhile.");
        assert_eq!(step(0, 0).percent, Some(0));
        assert_eq!(step(5, 5).percent, Some(WHOLE));
    }
}
