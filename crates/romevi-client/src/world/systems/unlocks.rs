// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The `unlock_...` systems: what the game locks behind story progress is open to the player,
//! kind by kind ([`Kind`]), as the server says. The game's own questions are answered
//! ([`romevi_game::unlocks`]); its table of unlocks is never written, so a kind that is off, a
//! player who left and a session that ended leave nothing behind. Outside the server's world
//! nothing is open. A resource may open or close single items (`player:SetUnlock`,
//! [`Order::Unlocks`]): their rules count before their kind.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use romevi_game::image::Image;
use romevi_game::unlocks::{self, UNLOCKED, asked, rules, table};
use romevi_natives::unlocks::{Kind, kind_of};
use romevi_session::Order;
use romevi_session::features::Features;

/// The kinds the server's last word opens, as a set; none before it said anything.
static WANTED: AtomicU32 = AtomicU32::new(0);

/// The kinds `features` opens, as a set.
pub(super) fn kinds(features: &Features) -> u32 {
    Kind::ALL
        .into_iter()
        .filter(|kind| features.system(kind.setting()))
        .fold(0, |set, kind| set | kind.bit())
}

/// The server's features arrived, on the session's thread.
pub(super) fn received(features: Option<&Features>) {
    WANTED.store(features.map_or(0, kinds), Ordering::Release);
}

/// The single items the server opened or closed for this player, from the session's thread: the
/// newest list counts.
pub(super) fn orders(received: &[Order]) {
    let newest = received.iter().rev().find_map(|order| match order {
        Order::Unlocks(items) => Some(items),
        _ => None,
    });
    let Some(items) = newest else {
        return;
    };
    match items.checked() {
        Some(items) => {
            tracing::info!("unlocks: the server has rules for {} item(s)", items.len());
            rules::replace(items);
        }
        None => tracing::warn!("unlocks: the server's list of items is too long; it is left out"),
    }
}

/// The session ended: the game's own locks count from here on.
pub(super) fn clear() {
    received(None);
    unlocks::clear();
    rules::in_force(false);
    rules::replace(Vec::new());
}

/// The kinds open in the server's world as it wants them, and none outside it. Whether that
/// changed anything.
pub(super) fn follow(free_roam: bool) -> bool {
    let wanted = if free_roam {
        WANTED.load(Ordering::Acquire)
    } else {
        0
    };
    rules::in_force(free_roam);
    let changed = unlocks::open() != wanted;
    if changed {
        unlocks::set(wanted);
    }
    changed
}

/// Once a frame: one comparison while nothing changed.
pub(super) fn tick(image: &Image, free_roam: bool) {
    let changed = follow(free_roam);
    if changed {
        tracing::info!("{}", describe(unlocks::open()));
    }
    if romevi_game::probe::unlocks() {
        probe(image, changed);
    }
}

/// One line for the log: the kinds that are open.
pub(super) fn describe(open: u32) -> String {
    let named: Vec<&str> = Kind::ALL
        .into_iter()
        .filter(|kind| open & kind.bit() != 0)
        .map(Kind::setting)
        .collect();
    if named.is_empty() {
        "unlocks: none open; the game's own locks count".to_owned()
    } else {
        format!("unlocks: open: {}", named.join(", "))
    }
}

/// The unlocks of one kind (or of none) in the game's table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Counted {
    pub in_table: usize,
    pub by_the_game: usize,
    pub answered: usize,
}

/// `entries` counted: one row per kind in [`Kind::ALL`]'s order, then the ids of no kind.
pub(super) fn count(entries: &[table::Entry], open: u32) -> [Counted; Kind::ALL.len() + 1] {
    let mut rows = [Counted::default(); Kind::ALL.len() + 1];
    for entry in entries {
        let kind = kind_of(entry.id);
        let row = &mut rows[kind.map_or(Kind::ALL.len(), |kind| kind as usize)];
        let unlocked = entry.flags & UNLOCKED != 0;
        let opened = kind.is_some_and(|kind| open & kind.bit() != 0);
        row.in_table += 1;
        row.by_the_game += usize::from(unlocked);
        row.answered += usize::from(unlocked || opened);
    }
    rows
}

/// The development probe's lines: the counts whenever what is open `changed`, and the ids of no
/// known kind as the game asks about them.
fn probe(image: &Image, changed: bool) {
    static UNKNOWN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    let new = asked::take_new();
    if !new.is_empty()
        && let Ok(mut unknown) = UNKNOWN.lock()
    {
        unknown.extend(new);
        let ids: Vec<String> = unknown.iter().map(|id| format!("{id:08X}")).collect();
        tracing::info!(
            "unlocks probe: ids of no kind asked about: {}",
            ids.join(" ")
        );
    }
    if !changed {
        return;
    }
    let Some(entries) = table::entries(image) else {
        tracing::warn!("unlocks probe: the game's table of unlocks cannot be read");
        return;
    };
    let names = Kind::ALL
        .map(Kind::setting)
        .into_iter()
        .chain(["of no kind"]);
    for (name, row) in names.zip(count(&entries, unlocks::open())) {
        tracing::info!(
            "unlocks probe: {name}: {} in the game's table, {} unlocked by the game, {} answered unlocked now",
            row.in_table,
            row.by_the_game,
            row.answered
        );
    }
}
