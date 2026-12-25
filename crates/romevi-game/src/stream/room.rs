// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! More places for archetype files: the archetype store's size raised by [`ARCHETYPE_FILE_ROOM`]
//! before the game sets the store up.
//!
//! A streaming module's slots are a range of streaming indexes reserved when the module is set
//! up, so the store cannot grow on a running game: its size has to be changed where the game's
//! start-up code gives it, before that code runs. Everything the game sizes from it (the items,
//! the bitmap of slots in use, the index range) then follows by the game's own code.
//!
//! **Off until the places are read from the game's image.** [`SITES`] lists the instructions of
//! the start-up code that give the store's size as an immediate, each with its exact bytes; it
//! is empty, because those places have not been read yet, and with no place known nothing is
//! changed. Once filled, every place must hold its exact stock bytes (or the raised ones, from an
//! earlier load) and the store must not be set up yet (its slot count still 0), or nothing is
//! changed; the log says which. Without the room, a full store refuses archetype files
//! (`routes::NO_ROOM`) and the game keeps running.
//!
//! To be read in the image before a place is listed: where the store (`MAP_TYPES_STORE`) is
//! set up and where its size comes from (an immediate here; a table looked up by name or a
//! fixed array need another shape, or are out); any other immediate sized by the same number
//! (the bitmap, the name lookup) that has to be raised with it; whether the streaming manager's
//! total index count follows the modules' sizes; whether the permanent request's table has a
//! limit of its own; and that attach runs before the set-up on every start.

use super::code::MAP_TYPES_STORE;
use super::slots::MOST_SLOTS;
use crate::image::Image;

/// How many more archetype files the store is given: as many files as one server may stream at
/// most (the protocol's `MAX_ASSET_FILES`), so all of them fit even if each were an archetype
/// file.
pub const ARCHETYPE_FILE_ROOM: u32 = 16_384;

/// Where the store keeps its slot count: 0 until the game sets the store up.
const STORE_SLOT_COUNT: u64 = super::code::STORE_SLOT_COUNT;

/// One instruction of the game's start-up code that gives the store's size as a 32-bit
/// immediate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    /// Its offset in the game's image.
    pub at: u64,
    /// Its exact bytes in this build.
    pub stock: &'static [u8],
    /// Where in them the immediate is.
    pub immediate_at: usize,
}

/// Every place that gives the store's size, read from this build's image: none yet (see the
/// module's notes). All are raised together, or none.
pub const SITES: &[Site] = &[];

/// Why the room is not raised.
pub type Why = &'static str;

/// No place of the store's size is known for this build.
pub const NOT_KNOWN: Why = "where the game sizes its archetype table is not known for this build";
/// The store is set up already (or its count can't be read): too late to size it.
pub const TOO_LATE: Why = "the game has set up its archetype table already";
/// A place's bytes are neither the stock ones nor the raised ones.
pub const NOT_EXPECTED: Why = "the code that sizes the archetype table is not as expected";
/// The places give different sizes, or the raised size is past what a store can hold.
pub const NOT_ONE_SIZE: Why = "the code that sizes the archetype table gives no one size";

/// What to do with the places.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Write these bytes at these places: the size `from` raised to `to`.
    Raise {
        writes: Vec<(usize, Vec<u8>)>,
        from: u32,
        to: u32,
    },
    /// Every place holds the raised size already (an earlier load put it there).
    Already { to: u32 },
    /// Nothing is changed, and why.
    Leave(Why),
}

/// The immediate of `site` in `bytes`.
fn immediate(site: &Site, bytes: &[u8]) -> Option<u32> {
    let at = site.immediate_at;
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// `site`'s stock bytes with the size raised to `to`.
fn raised(site: &Site, to: u32) -> Vec<u8> {
    let mut bytes = site.stock.to_vec();
    bytes[site.immediate_at..site.immediate_at + 4].copy_from_slice(&to.to_le_bytes());
    bytes
}

/// The one size every place gives in its stock bytes, raised; none when they differ or the
/// raised size is past what a store can hold.
fn sizes(sites: &[Site]) -> Option<(u32, u32)> {
    let mut stock = sites.iter().map(|site| immediate(site, site.stock));
    let from = stock.next()??;
    if !stock.all(|size| size == Some(from)) {
        return None;
    }
    let to = from.checked_add(ARCHETYPE_FILE_ROOM)?;
    (to <= MOST_SLOTS).then_some((from, to))
}

/// What to do, given each place's bytes now (`now[i]` for `sites[i]`) and the store's slot count
/// now (none when it can't be read).
pub fn plan(sites: &[Site], now: &[Vec<u8>], store_slots: Option<u32>) -> Plan {
    if sites.is_empty() {
        return Plan::Leave(NOT_KNOWN);
    }
    let Some((from, to)) = sizes(sites) else {
        return Plan::Leave(NOT_ONE_SIZE);
    };
    let pairs = || sites.iter().zip(now);
    if now.len() == sites.len() && pairs().all(|(site, bytes)| *bytes == raised(site, to)) {
        return Plan::Already { to };
    }
    if now.len() != sites.len() || !pairs().all(|(site, bytes)| bytes == site.stock) {
        return Plan::Leave(NOT_EXPECTED);
    }
    if store_slots != Some(0) {
        return Plan::Leave(TOO_LATE);
    }
    let writes = sites
        .iter()
        .map(|site| (site.at as usize, raised(site, to)))
        .collect();
    Plan::Raise { writes, from, to }
}

/// What came of it, for the framework's log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raised {
    /// Raised now, from one size to the other.
    Now { from: u32, to: u32 },
    /// Raised by an earlier load.
    Before { to: u32 },
    /// Not raised, and why.
    Not(Why),
}

/// Raises the store's size over the game the runtime mapped, if every place is as expected and
/// the store is not set up yet. Call once, at attach, before the game runs.
pub fn install(image: &Image) -> Raised {
    install_sites(image, SITES)
}

fn install_sites(image: &Image, sites: &[Site]) -> Raised {
    let now: Vec<Vec<u8>> = sites
        .iter()
        .map(|site| {
            let mut bytes = vec![0; site.stock.len()];
            if image.read_into(image.at(site.at), &mut bytes) {
                bytes
            } else {
                Vec::new()
            }
        })
        .collect();
    let store_slots = image.read_u32(image.at(MAP_TYPES_STORE) + STORE_SLOT_COUNT);
    match plan(sites, &now, store_slots) {
        Plan::Leave(why) => Raised::Not(why),
        Plan::Already { to } => Raised::Before { to },
        Plan::Raise { writes, from, to } => match write(image, sites, &writes) {
            Ok(()) => Raised::Now { from, to },
            Err(why) => Raised::Not(why),
        },
    }
}

/// Writes every place, or none: a place that fails puts back those written before it.
fn write(image: &Image, sites: &[Site], writes: &[(usize, Vec<u8>)]) -> Result<(), Why> {
    let read = |at: usize, out: &mut [u8]| image.read_into(at as u64, out);
    let base = image.base as usize;
    for (done, (site, (at, bytes))) in sites.iter().zip(writes).enumerate() {
        let place = (base + at) as *mut u8;
        // SAFETY: a place of the game's start-up code whose stock bytes were compared above and
        // are compared again with every other thread stopped; only the immediate of one whole
        // instruction changes, before the code that runs it has run (the store is not set up).
        let put = unsafe { crate::guards::patch::replace(place, site.stock, bytes, &read) };
        if let Err(why) = put {
            for (site, (at, bytes)) in sites.iter().zip(writes).take(done) {
                let place = (base + at) as *mut u8;
                // SAFETY: as above: the bytes this wrote are put back to the stock ones.
                let _ = unsafe { crate::guards::patch::replace(place, bytes, site.stock, &read) };
            }
            return Err(why);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "room_tests.rs"]
mod tests;
