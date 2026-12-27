// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The table of recordings under way, from each one's order to its end.

use super::{Done, ENDING_GRACE, Kept, Of, START_PATIENCE, STOP_PATIENCE, parts, settings};
use crate::store::recordings::{Shelf, Writer};
use crate::world::recordings::{self as rules, Limits, Use};
use romevi_session::mp4::Codec;
use std::collections::BTreeMap;
use std::time::Instant;

/// What a recording the game never answered is refused with.
pub(super) const NOT_ANSWERED: &str = "the player's game did not answer";

/// One recording, from its order to its end.
#[derive(Debug)]
struct Live {
    resource: String,
    player: u64,
    of: Of,
    writer: Writer,
    asked: Instant,
    /// When the game said it started.
    started: Option<Instant>,
    /// How far it reaches, as its last part said (a voice recording's Ogg granule, a screen
    /// recording's ticks).
    reached: u64,
    /// The codec a screen recording's first part named.
    codec: Option<Codec>,
    /// It is ending: why, and since when.
    ending: Option<(&'static str, Instant)>,
    /// The server asked the game to stop it, at this time; the game's end is waited for.
    stop_asked: Option<Instant>,
    /// The game is to be told to stop it (the server ended it: a full room, a broken part, a
    /// resource that stopped).
    tell_stop: bool,
}

/// Every recording under way, and the shelf they go to.
pub(crate) struct Table {
    shelf: Shelf,
    convars: romevi_script::Convars,
    live: BTreeMap<u64, Live>,
    /// The bytes each resource keeps: read from the disk when a recording begins, and counted on
    /// from there, so a part costs no look at the folders.
    kept: BTreeMap<String, u64>,
}

impl Table {
    /// A table on the shelf in `root`, with the owner's settings in `convars`. Recordings a
    /// stopped server left under way are renamed in first.
    pub(crate) fn new(root: std::path::PathBuf, convars: romevi_script::Convars) -> Self {
        let shelf = Shelf::new(root);
        let recovered = shelf.recover();
        if recovered > 0 {
            crate::info!(
                "recordings",
                "{recovered} left under way were kept as they were"
            );
        }
        Self {
            shelf,
            convars,
            live: BTreeMap::new(),
            kept: BTreeMap::new(),
        }
    }

    /// The shelf, for the scripts' calls.
    pub(crate) fn shelf(&self) -> &Shelf {
        &self.shelf
    }

    /// What the owner allows now.
    pub(crate) fn limits(&self) -> Limits {
        self.convars
            .read()
            .map(|convars| settings::limits(&convars))
            .unwrap_or_else(|_| settings::limits(&BTreeMap::new()))
    }

    fn used(&self, resource: &str) -> Use {
        Use {
            resource: self.kept.get(resource).copied().unwrap_or(0),
            total: self.kept.values().sum(),
            under_way: self.live.len(),
            player_busy: false,
        }
    }

    /// Recording `id` of `player`'s voice or screen (`of`) for `resource`, named `name`, at `now`: its file is
    /// begun, and the game may be ordered. Its whole name, or why not.
    pub(crate) fn begin(
        &mut self,
        (id, player, of): (u64, u64, Of),
        resource: &str,
        name: &str,
        now: Instant,
    ) -> Result<String, String> {
        self.kept = self.shelf.used();
        let format = of.format();
        let mut used = self.used(resource);
        used.player_busy = self
            .live
            .values()
            .any(|live| live.player == player && live.of.kind() == of.kind());
        rules::may_start(&self.limits(), &used)?;
        if self.live.contains_key(&id) {
            return Err("a recording of this number is under way".to_owned());
        }
        let writer = self
            .shelf
            .begin(resource, name, format)
            .map_err(|why| format!("{why:#}"))?;
        let whole = writer.name().to_owned();
        self.live.insert(
            id,
            Live {
                resource: resource.to_owned(),
                player,
                of,
                writer,
                asked: now,
                started: None,
                reached: 0,
                codec: None,
                ending: None,
                stop_asked: None,
                tell_stop: false,
            },
        );
        Ok(whole)
    }

    /// The same for a script that gave no name: with the first of `names` that is free.
    pub(crate) fn begin_unnamed(
        &mut self,
        (id, player, of): (u64, u64, Of),
        resource: &str,
        mut names: impl Iterator<Item = String>,
        now: Instant,
    ) -> Result<String, String> {
        let name = names
            .find(|name| !self.shelf.is_taken(resource, name, of.format()))
            .ok_or("no name was free for the recording")?;
        self.begin((id, player, of), resource, &name, now)
    }

    /// The order could not reach the game: the recording goes.
    pub(crate) fn not_ordered(&mut self, id: u64) {
        if let Some(live) = self.live.remove(&id) {
            live.writer.discard();
        }
    }

    /// `player`'s game started recording `id`: the resource that asked, if it is theirs.
    pub(crate) fn started(&mut self, player: u64, id: u64, now: Instant) -> Option<String> {
        let live = self
            .live
            .get_mut(&id)
            .filter(|live| live.player == player)?;
        if live.started.is_some() || live.ending.is_some() {
            return None;
        }
        live.started = Some(now);
        Some(live.resource.clone())
    }

    /// `player`'s game refused recording `id`: the resource that asked, if it is theirs.
    pub(crate) fn refused(&mut self, player: u64, id: u64) -> Option<String> {
        let live = self.live.get(&id).filter(|live| live.player == player)?;
        if live.started.is_some() {
            return None;
        }
        let live = self.live.remove(&id)?;
        live.writer.discard();
        Some(live.resource)
    }

    /// `player`'s game ended recording `id`, for `reason`, at `now`.
    pub(crate) fn ended(&mut self, player: u64, id: u64, reason: &'static str, now: Instant) {
        if let Some(live) = self.live.get_mut(&id).filter(|live| live.player == player) {
            live.ending.get_or_insert((reason, now));
        }
    }

    /// A script asked recording `id` of `resource` to stop at `now`: the player to tell, if it
    /// is under way.
    pub(crate) fn stop(&mut self, resource: &str, id: u64, now: Instant) -> Option<u64> {
        let live = self
            .live
            .get_mut(&id)
            .filter(|live| live.resource == resource)?;
        if live.ending.is_some() || live.stop_asked.is_some() {
            return None;
        }
        live.stop_asked = Some(now);
        Some(live.player)
    }

    /// `player` left at `now`: their recordings end (`left`).
    pub(crate) fn player_left(&mut self, player: u64, now: Instant) {
        for live in self.live.values_mut().filter(|live| live.player == player) {
            live.ending.get_or_insert(("left", now));
        }
    }

    /// `resource` stopped at `now`: its recordings end (`stopped`), and their games are told.
    pub(crate) fn resource_stopped(&mut self, resource: &str, now: Instant) {
        for live in self
            .live
            .values_mut()
            .filter(|live| live.resource == resource)
        {
            if live.ending.is_none() {
                live.ending = Some(("stopped", now));
                live.tell_stop = true;
            }
        }
    }

    /// A part of recording `id` from `player`'s game at `now`. The parts come on a stream of their own, so
    /// the first ones can be here before the game's word that it started: they are kept too, and go with the
    /// file when that word never comes.
    pub(crate) fn part(&mut self, player: u64, id: u64, bytes: &[u8], now: Instant) -> Kept {
        let limits = self.limits();
        let Some(live) = self.live.get(&id).filter(|live| live.player == player) else {
            return Kept::Unknown;
        };
        let grace = live
            .ending
            .is_none_or(|(_, at)| now.saturating_duration_since(at) < ENDING_GRACE);
        if !grace {
            return Kept::Unknown;
        }
        let used = self.used(&live.resource.clone());
        let checked = parts::check(live.of, bytes, live.writer.bytes() == 0, live.codec);
        let (reason, checked) = match checked {
            None => ("failed", None),
            Some(_) if !rules::may_keep(&limits, &used, bytes.len() as u64) => ("full", None),
            Some(checked) => ("", Some(checked)),
        };
        let Some(live) = self.live.get_mut(&id) else {
            return Kept::Unknown;
        };
        let appended = checked.is_some() && live.writer.append(bytes).is_ok();
        if let (true, Some(checked)) = (appended, checked) {
            live.reached = checked.reached.unwrap_or(live.reached);
            live.codec = checked.codec.or(live.codec);
            *self.kept.entry(live.resource.clone()).or_default() += bytes.len() as u64;
            return checked.codec.map_or(Kept::Yes, Kept::First);
        }
        let reason = if reason.is_empty() { "failed" } else { reason };
        if live.ending.is_none() {
            live.ending = Some((reason, now));
            live.tell_stop = true;
        }
        Kept::Ended
    }

    /// Delete recording `whole` of `resource`: whether there was one.
    pub(crate) fn delete(&mut self, resource: &str, whole: &str) -> anyhow::Result<bool> {
        let bytes = self
            .shelf
            .info(resource, whole)?
            .map_or(0, |info| info.bytes);
        let deleted = self.shelf.delete(resource, whole)?;
        if deleted && let Some(kept) = self.kept.get_mut(resource) {
            *kept = kept.saturating_sub(bytes);
        }
        Ok(deleted)
    }

    /// The bytes and the seconds recording `id` of `resource` has kept so far, and the codec a
    /// screen recording's first part named, if under way.
    pub(crate) fn progress(&self, resource: &str, id: u64) -> Option<(u64, f64, Option<Codec>)> {
        let live = self
            .live
            .get(&id)
            .filter(|live| live.resource == resource)?;
        let seconds = parts::seconds(live.of, live.reached);
        Some((live.writer.bytes(), seconds, live.codec))
    }

    /// The most bytes a second `player`'s capture stream is read at: what their recordings under
    /// way may come at together.
    pub(crate) fn rate_of(&self, player: u64) -> u64 {
        let rates = self
            .live
            .values()
            .filter(|live| live.player == player)
            .map(|live| live.of.bytes_per_second());
        rules::read_rate(rates)
    }

    /// What recording `id` is of, if it is under way.
    pub(crate) fn of(&self, id: u64) -> Option<Of> {
        self.live.get(&id).map(|live| live.of)
    }

    /// The whole name recording `id` is written as, if it is under way.
    pub(crate) fn name_of(&self, id: u64) -> Option<String> {
        self.live.get(&id).map(|live| live.writer.name().to_owned())
    }

    /// Whether `resource`'s recording `whole` is under way (it cannot be deleted then).
    pub(crate) fn under_way(&self, resource: &str, whole: &str) -> bool {
        self.live
            .values()
            .any(|live| live.resource == resource && live.writer.name() == whole)
    }

    /// What is due at `now`: the games to tell to stop (player, recording), and the recordings
    /// done.
    pub(crate) fn due(&mut self, now: Instant) -> (Vec<(u64, u64)>, Vec<Done>) {
        let longest = self.limits().longest;
        let mut stops = Vec::new();
        for (id, live) in &mut self.live {
            let ran = live.started.map_or(std::time::Duration::ZERO, |at| {
                now.saturating_duration_since(at)
            });
            if ran >= longest && live.ending.is_none() {
                live.ending = Some(("length", now));
                live.tell_stop = true;
            }
            if std::mem::take(&mut live.tell_stop) {
                stops.push((live.player, *id));
            }
            let late_stop = live
                .stop_asked
                .is_some_and(|at| now.saturating_duration_since(at) >= STOP_PATIENCE);
            if late_stop && live.ending.is_none() {
                live.ending = Some(("stopped", now));
            }
        }
        let done: Vec<u64> = self
            .live
            .iter()
            .filter(|(_, live)| is_done(live, now))
            .map(|(id, _)| *id)
            .collect();
        let finished = done
            .into_iter()
            .filter_map(|id| self.live.remove(&id).map(|live| self.finish(id, live)))
            .collect();
        (stops, finished)
    }

    /// Recording `id`'s end: its file named, and what the scripts hear.
    fn finish(&self, id: u64, live: Live) -> Done {
        if live.started.is_none() {
            live.writer.discard();
            let why = match live.ending {
                Some((reason, _)) => reason.to_owned(),
                None => NOT_ANSWERED.to_owned(),
            };
            return Done::Refused {
                id,
                resource: live.resource,
                why,
            };
        }
        let whole = live.writer.name().to_owned();
        let reason = live.ending.map_or("stopped", |(reason, _)| reason);
        let kept = live.writer.finish();
        let file = kept
            .then(|| self.shelf.info(&live.resource, &whole).ok().flatten())
            .flatten();
        Done::Ended {
            id,
            resource: live.resource,
            reason,
            file,
        }
    }
}

/// Whether `live` is over at `now`: ended past its grace, or never answered.
fn is_done(live: &Live, now: Instant) -> bool {
    match live.ending {
        Some((_, at)) => {
            live.started.is_none() || now.saturating_duration_since(at) >= ENDING_GRACE
        }
        None => {
            live.started.is_none() && now.saturating_duration_since(live.asked) >= START_PATIENCE
        }
    }
}
