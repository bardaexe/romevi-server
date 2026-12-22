// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A copy's number plate, a part of the vehicles' state step (`super::state`): the decisions
//! alone, over [`Workshop`]. No native takes a plate's text, so the game side reads and writes it
//! in the game's memory (`romevi_game::entities::number_plate`), only where this game build has
//! the layout as read.
//!
//! Every [`PLATE_EVERY`], per copy:
//!
//! - **The views have a plate:** the copy's text is read and, when it differs, the views' is
//!   written (so a plate the game changed, by a look fitted or a reset, is put back). If the game
//!   still has not built the plate again [`PLATE_REBUILD_WAIT`] after a write (its rebuild bit is
//!   still set), that is logged once: it is how a plate that is not drawn is seen without eyes.
//! - **The views have none and this game simulates the car:** the copy's text, once the game
//!   made one (its first byte is not 0) and it is a plate (`Plate`), is said (`vehicle.plate`);
//!   again after [`REPORT_AGAIN`] while the views still have none.
//! - **The views have none and another game simulates it:** nothing.

use std::time::{Duration, Instant};

use romevi_session::packet::ToServer;
use romevi_session::plate::{MAX_PLATE, Plate};

use super::state::{Car, REPORT_AGAIN, Workshop};

/// How often the copies' plates are looked at.
pub(super) const PLATE_EVERY: Duration = Duration::from_secs(1);
/// How long after a write the game has to build the plate again before that is logged.
pub(super) const PLATE_REBUILD_WAIT: Duration = Duration::from_secs(5);

/// A copy's plate as the game keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Reading {
    /// The text, padded with NULs; all NUL while the game has not made one.
    pub(super) text: [u8; MAX_PLATE],
    /// The game is still to build the plate again from the text.
    pub(super) rebuilding: bool,
}

/// What this game did with one copy's plate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct NumberPlate {
    /// When this game last wrote the views' text on the copy, until its rebuild was looked at.
    written: Option<Instant>,
    /// What this game last said, and when.
    reported: Option<([u8; MAX_PLATE], Instant)>,
}

/// One copy's plate looked at (the module's rules). `unbuilt` is whether "not rebuilt" was
/// logged already. What to say, if anything.
pub(super) fn plate(
    workshop: &mut impl Workshop,
    car: &Car,
    kept: &mut NumberPlate,
    unbuilt: &mut bool,
    now: Instant,
) -> Option<ToServer> {
    if let Some(view) = car.view.plate {
        let reading = workshop.plate(car.guid)?;
        if reading.text != view.bytes() {
            if workshop.write_plate(car.guid, view.bytes()) {
                kept.written = Some(now);
            }
        } else if let Some(at) = kept.written
            && now.saturating_duration_since(at) >= PLATE_REBUILD_WAIT
        {
            kept.written = None;
            if reading.rebuilding && !*unbuilt {
                *unbuilt = true;
                tracing::warn!("plates: the game did not rebuild the plate of a copy");
            }
        }
        return None;
    }
    if !car.simulating {
        return None;
    }
    let reading = workshop.plate(car.guid)?;
    if reading.text[0] == 0 {
        return None;
    }
    let plate = Plate::from_bytes(reading.text).ok()?;
    let said = kept.reported.is_some_and(|(text, at)| {
        text == reading.text && now.saturating_duration_since(at) < REPORT_AGAIN
    });
    if said {
        return None;
    }
    kept.reported = Some((reading.text, now));
    Some(ToServer::Plate {
        entity: car.id.get(),
        plate: plate.as_str().to_owned(),
    })
}
