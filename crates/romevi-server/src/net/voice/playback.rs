// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Voice recordings played to players (`VoicePlayback.Play`), as plain rules beside the relay's
//! routing: the playbacks, how many frames each owes at a moment, and who hears each frame. The
//! caller says what time it is and who is where; reading the files and sending is
//! `net::voice::playing`'s.
//!
//! A playback speaks as a speaker no player can be ([`speaker_of`]): from
//! [`PLAYBACK_SPEAKER_BASE`] up, so a player's mute or volume never reaches it and it is never
//! taken for a player who speaks.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::datagram::voice::{Heard, MAX_VOLUME};

use super::relay::Presence;
use crate::world::voice::playback::{Audience, MAX_RANGE};

/// The first speaker number of a playback: far above any player's id (`PlayerId` numbers count
/// up from 1 and are never near it).
pub(crate) const PLAYBACK_SPEAKER_BASE: u64 = 1 << 62;
/// The most playbacks under way on the server.
pub(crate) const MOST_PLAYBACKS: usize = 16;
/// The most playbacks one listener hears at once (their game mixes 64 speakers in all).
pub(crate) const MOST_PER_LISTENER: usize = 4;
/// The most frames one playback sends at once when it is late; older ones are skipped.
pub(crate) const CATCH_UP: u64 = 3;
/// How long one frame of voice is.
pub(crate) const FRAME: Duration = Duration::from_millis(40);
/// Refused: too many play.
pub(crate) const BUSY: &str = "as many recordings as the server allows are playing";
/// Refused: a range out of bounds or a place not on the map.
pub(crate) const BAD_PLACE: &str = "a placed playback needs a place and a range of 1 to 100 metres";

/// One playback.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Playback {
    pub resource: String,
    pub audience: Audience,
    /// In percent, 0 to [`MAX_VOLUME`].
    pub volume: u8,
    /// The voice effect it is heard through, by name.
    pub effect: Option<String>,
    /// Whether a recording of a listener's game may hold it.
    pub recordable: bool,
    started: Instant,
    /// The frames taken so far (sent or skipped).
    taken: u64,
}

/// How a playback sounds, and whether it may be recorded.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Shape {
    /// In percent, kept to [`MAX_VOLUME`].
    pub volume: u8,
    /// The voice effect it is heard through, by name.
    pub effect: Option<String>,
    /// Whether a recording of a listener's game may hold it.
    pub recordable: bool,
}

/// The frames a playback owes now: how many to send, and how many to skip first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Owed {
    pub id: u64,
    pub skip: u64,
    pub send: u64,
}

/// Every playback under way.
#[derive(Debug, Default)]
pub(crate) struct Playbacks {
    list: BTreeMap<u64, Playback>,
    next: u64,
}

/// The speaker a playback's frames carry.
pub(crate) fn speaker_of(id: u64) -> u64 {
    PLAYBACK_SPEAKER_BASE + id
}

impl Playbacks {
    /// A new playback of `resource` for `audience` as `shape` says, starting at `now`: its number, or
    /// why not.
    pub(crate) fn add(
        &mut self,
        resource: &str,
        audience: Audience,
        shape: Shape,
        now: Instant,
    ) -> Result<u64, &'static str> {
        if self.list.len() >= MOST_PLAYBACKS {
            return Err(BUSY);
        }
        if let Audience::Near { at, range, .. } = &audience {
            let placed = at.iter().all(|axis| axis.is_finite());
            if !placed || !(1.0..=MAX_RANGE).contains(range) {
                return Err(BAD_PLACE);
            }
        }
        self.next += 1;
        let playback = Playback {
            resource: resource.to_owned(),
            audience,
            volume: shape.volume.min(MAX_VOLUME),
            effect: shape.effect,
            recordable: shape.recordable,
            started: now,
            taken: 0,
        };
        self.list.insert(self.next, playback);
        Ok(self.next)
    }

    /// Ends playback `id` of `resource`: whether it was under way.
    pub(crate) fn stop(&mut self, resource: &str, id: u64) -> bool {
        let found = self.list.get(&id).is_some_and(|p| p.resource == resource);
        found && self.list.remove(&id).is_some()
    }

    /// Ends playback `id`, whoever's (its file ended, or could not be read).
    pub(crate) fn end(&mut self, id: u64) -> Option<Playback> {
        self.list.remove(&id)
    }

    /// The playbacks of `resource`, ended because it stopped.
    pub(crate) fn resource_stopped(&mut self, resource: &str) -> Vec<u64> {
        let ids: Vec<u64> = self
            .list
            .iter()
            .filter(|(_, playback)| playback.resource == resource)
            .map(|(id, _)| *id)
            .collect();
        for id in &ids {
            self.list.remove(id);
        }
        ids
    }

    /// Whether playback `id` is under way.
    pub(crate) fn playing(&self, id: u64) -> bool {
        self.list.contains_key(&id)
    }

    /// What each playback owes at `now`: one frame every [`FRAME`] since it started, at most
    /// [`CATCH_UP`] at once (the older ones skipped). The frames are counted as taken.
    pub(crate) fn due(&mut self, now: Instant) -> Vec<Owed> {
        let mut owed = Vec::new();
        for (id, playback) in &mut self.list {
            let elapsed = now.saturating_duration_since(playback.started);
            let should = (elapsed.as_nanos() / FRAME.as_nanos()) as u64 + 1;
            let behind = should.saturating_sub(playback.taken);
            if behind == 0 {
                continue;
            }
            let send = behind.min(CATCH_UP);
            playback.taken = should;
            owed.push(Owed {
                id: *id,
                skip: behind - send,
                send,
            });
        }
        owed
    }

    /// When the next frame is due, if anything plays.
    pub(crate) fn next_due(&self) -> Option<Instant> {
        self.list
            .values()
            .map(|playback| {
                let frames = u32::try_from(playback.taken).unwrap_or(u32::MAX);
                playback.started + FRAME * frames
            })
            .min()
    }

    /// Playback `id` itself.
    pub(crate) fn get(&self, id: u64) -> Option<&Playback> {
        self.list.get(&id)
    }

    /// Who hears each of `ids` now, the players being `roster` (in id order), and how: a
    /// listener hears at most [`MOST_PER_LISTENER`] playbacks, the oldest first.
    pub(crate) fn listeners(
        &self,
        ids: &[u64],
        roster: &[Presence],
    ) -> BTreeMap<u64, Vec<(u64, Heard)>> {
        let mut heard_by: BTreeMap<u64, usize> = BTreeMap::new();
        let mut routed = BTreeMap::new();
        for id in ids {
            let Some(playback) = self.list.get(id) else {
                continue;
            };
            let mut list = Vec::new();
            for presence in roster {
                let Some(heard) = hears(&playback.audience, presence) else {
                    continue;
                };
                let count = heard_by.entry(presence.id).or_default();
                if *count < MOST_PER_LISTENER {
                    *count += 1;
                    list.push((presence.id, heard));
                }
            }
            routed.insert(*id, list);
        }
        routed
    }
}

/// How `listener` hears a playback for `audience`, if they do.
fn hears(audience: &Audience, listener: &Presence) -> Option<Heard> {
    match audience {
        Audience::Players(players) => players.contains(&listener.id).then_some(Heard::Channel),
        Audience::Near { at, range, bucket } => {
            let squared: f32 = at
                .iter()
                .zip(&listener.position)
                .map(|(a, b)| (a - b) * (a - b))
                .sum();
            let near = listener.bucket == *bucket && squared.sqrt() <= *range;
            near.then_some(Heard::Near {
                range: *range,
                at: *at,
            })
        }
    }
}

#[cfg(test)]
#[path = "playback_tests.rs"]
mod tests;
