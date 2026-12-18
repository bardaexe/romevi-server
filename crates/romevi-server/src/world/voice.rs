// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What scripts decide about voice: named ranges (how far a voice carries), each player's
//! range, channels whose members hear each other wherever they are, and how one listener hears
//! one speaker (muted, or louder or quieter). Pure data: the voice relay asks it who a speaker
//! reaches, and how loud.
use romevi_session::datagram::voice::{DEFAULT_VOLUME, MAX_VOLUME};
use std::collections::{BTreeMap, BTreeSet};

/// The longest name of a range or a channel, in bytes.
pub(crate) const MAX_NAME: usize = 64;
/// The fewest and most metres a named range carries.
pub(crate) const RANGE_METRES: std::ops::RangeInclusive<f32> = 1.0..=1000.0;

/// How a player is in a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Membership {
    /// Hears the channel, and is heard on it whenever they talk.
    Talk,
    /// Hears the channel, and is heard on it only while transmitting.
    Radio,
    /// Hears the channel only.
    Listen,
}

impl Membership {
    /// Its name in the scripting API.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Talk => "talk",
            Self::Radio => "radio",
            Self::Listen => "listen",
        }
    }

    /// The membership a script names.
    pub(crate) fn named(name: &str) -> Option<Self> {
        match name {
            "talk" => Some(Self::Talk),
            "radio" => Some(Self::Radio),
            "listen" => Some(Self::Listen),
            _ => None,
        }
    }
}

/// What scripts set about one player.
#[derive(Clone, Debug, Default)]
struct Choice {
    /// Their named range; none (or one since removed) is the server's own radius.
    range: Option<String>,
    /// Heard on their radio channels.
    transmitting: bool,
}

/// How one listener hears one speaker, as scripts set it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hearing {
    /// The listener's game is not sent the speaker's voice at all.
    muted: bool,
    /// How loud, in percent.
    volume: u8,
}

impl Default for Hearing {
    fn default() -> Self {
        Self {
            muted: false,
            volume: DEFAULT_VOLUME,
        }
    }
}

/// Every range, channel and player choice scripts made.
#[derive(Default)]
pub(crate) struct Talk {
    ranges: BTreeMap<String, f32>,
    choices: BTreeMap<u64, Choice>,
    channels: BTreeMap<String, BTreeMap<u64, Membership>>,
    /// By listener, then speaker; only pairs that differ from the default are kept.
    hearing: BTreeMap<(u64, u64), Hearing>,
}

/// A name of 1 to [`MAX_NAME`] bytes, printable and without spaces.
pub(crate) fn valid_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_graphic())
}

impl Talk {
    /// Range `name` carries `metres` from now on. False when either is out of bounds.
    pub(crate) fn set_range(&mut self, name: &str, metres: f32) -> bool {
        if !valid_name(name) || !metres.is_finite() || !RANGE_METRES.contains(&metres) {
            return false;
        }
        self.ranges.insert(name.to_owned(), metres);
        true
    }

    /// Takes range `name` away: its players carry the server's radius until given another.
    pub(crate) fn remove_range(&mut self, name: &str) -> bool {
        self.ranges.remove(name).is_some()
    }

    /// Every named range, by name.
    pub(crate) fn ranges(&self) -> &BTreeMap<String, f32> {
        &self.ranges
    }

    /// Player `id` talks at range `name` from now on (none: the server's radius). False when
    /// there is no such range.
    pub(crate) fn set_player_range(&mut self, id: u64, name: Option<&str>) -> bool {
        if name.is_some_and(|name| !self.ranges.contains_key(name)) {
            return false;
        }
        self.choices.entry(id).or_default().range = name.map(str::to_owned);
        true
    }

    /// Player `id`'s range, while it is one of the ranges.
    pub(crate) fn player_range(&self, id: u64) -> Option<&str> {
        let name = self.choices.get(&id)?.range.as_deref()?;
        self.ranges.contains_key(name).then_some(name)
    }

    /// How far player `id` carries: their range's metres, else `radius`.
    pub(crate) fn reach(&self, id: u64, radius: f32) -> f32 {
        self.player_range(id)
            .and_then(|name| self.ranges.get(name).copied())
            .unwrap_or(radius)
    }

    /// Player `id` is heard on their radio channels (or no longer).
    pub(crate) fn set_transmitting(&mut self, id: u64, on: bool) {
        self.choices.entry(id).or_default().transmitting = on;
    }

    pub(crate) fn transmitting(&self, id: u64) -> bool {
        self.choices
            .get(&id)
            .is_some_and(|choice| choice.transmitting)
    }

    /// Player `id` is in channel `name` as `membership` (in place of how they were). False when
    /// the name is out of bounds.
    pub(crate) fn join(&mut self, id: u64, name: &str, membership: Membership) -> bool {
        if !valid_name(name) {
            return false;
        }
        self.channels
            .entry(name.to_owned())
            .or_default()
            .insert(id, membership);
        true
    }

    /// Player `id` leaves channel `name`; whether they were in it. An empty channel goes.
    pub(crate) fn leave(&mut self, id: u64, name: &str) -> bool {
        let Some(members) = self.channels.get_mut(name) else {
            return false;
        };
        let was = members.remove(&id).is_some();
        if members.is_empty() {
            self.channels.remove(name);
        }
        was
    }

    /// The channels player `id` is in, and how.
    pub(crate) fn player_channels(&self, id: u64) -> BTreeMap<&str, Membership> {
        self.channels
            .iter()
            .filter_map(|(name, members)| Some((name.as_str(), *members.get(&id)?)))
            .collect()
    }

    /// The members of channel `name`, and how.
    pub(crate) fn channel(&self, name: &str) -> Option<&BTreeMap<u64, Membership>> {
        self.channels.get(name)
    }

    /// Everyone who hears `speaker` on a channel now: the other members of each channel the
    /// speaker talks on (`talk`, or `radio` while transmitting).
    pub(crate) fn channel_listeners(&self, speaker: u64) -> BTreeSet<u64> {
        let transmitting = self.transmitting(speaker);
        let mut listeners = BTreeSet::new();
        for members in self.channels.values() {
            let heard = match members.get(&speaker) {
                Some(Membership::Talk) => true,
                Some(Membership::Radio) => transmitting,
                Some(Membership::Listen) | None => false,
            };
            if heard {
                listeners.extend(members.keys().filter(|id| **id != speaker));
            }
        }
        listeners
    }

    /// Changes how `listener` hears `speaker`; false when they are the same player or either
    /// is none.
    fn hear(&mut self, listener: u64, speaker: u64, change: impl FnOnce(&mut Hearing)) -> bool {
        if listener == speaker || listener == 0 || speaker == 0 {
            return false;
        }
        let mut hearing = self.hearing(listener, speaker);
        change(&mut hearing);
        if hearing == Hearing::default() {
            self.hearing.remove(&(listener, speaker));
        } else {
            self.hearing.insert((listener, speaker), hearing);
        }
        true
    }

    fn hearing(&self, listener: u64, speaker: u64) -> Hearing {
        self.hearing
            .get(&(listener, speaker))
            .copied()
            .unwrap_or_default()
    }

    /// `listener` no longer hears `speaker` at all (or again). False when they are the same
    /// player.
    pub(crate) fn set_muted(&mut self, listener: u64, speaker: u64, muted: bool) -> bool {
        self.hear(listener, speaker, |hearing| hearing.muted = muted)
    }

    pub(crate) fn muted(&self, listener: u64, speaker: u64) -> bool {
        self.hearing(listener, speaker).muted
    }

    /// `listener` hears `speaker` at `percent` (0 to [`MAX_VOLUME`]). False when out of bounds
    /// or they are the same player.
    pub(crate) fn set_volume(&mut self, listener: u64, speaker: u64, percent: u8) -> bool {
        percent <= MAX_VOLUME && self.hear(listener, speaker, |hearing| hearing.volume = percent)
    }

    /// How loud `listener` hears `speaker`, in percent.
    pub(crate) fn volume(&self, listener: u64, speaker: u64) -> u8 {
        self.hearing(listener, speaker).volume
    }

    /// Player `id` left the server: everything about them goes.
    pub(crate) fn forget(&mut self, id: u64) {
        self.hearing
            .retain(|(listener, speaker), _| *listener != id && *speaker != id);
        self.choices.remove(&id);
        self.channels.retain(|_, members| {
            members.remove(&id);
            !members.is_empty()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_are_named_values_and_a_removed_one_falls_back() {
        let mut talk = Talk::default();
        assert!(talk.set_range("whisper", 2.0));
        assert!(talk.set_range("megaphone", 250.0));
        for (name, metres) in [
            ("", 5.0),
            ("two words", 5.0),
            ("far", 1001.0),
            ("x", f32::NAN),
        ] {
            assert!(!talk.set_range(name, metres), "{name} {metres}");
        }
        assert!(!talk.set_player_range(1, Some("shout")));
        assert!(talk.set_player_range(1, Some("whisper")));
        assert_eq!(talk.reach(1, 30.0), 2.0);
        assert_eq!(talk.reach(2, 30.0), 30.0);
        assert!(talk.set_range("whisper", 3.0));
        assert_eq!(talk.reach(1, 30.0), 3.0);
        assert!(talk.remove_range("whisper"));
        assert_eq!((talk.player_range(1), talk.reach(1, 30.0)), (None, 30.0));
        assert!(!talk.remove_range("whisper"));
        assert_eq!(talk.ranges().len(), 1);
    }

    #[test]
    fn channels_carry_talk_always_radio_while_transmitting_and_listeners_never() {
        let mut talk = Talk::default();
        assert!(talk.join(1, "police", Membership::Talk));
        assert!(talk.join(2, "police", Membership::Radio));
        assert!(talk.join(3, "police", Membership::Listen));
        assert!(talk.join(2, "taxi", Membership::Talk));
        assert!(talk.join(4, "taxi", Membership::Talk));
        assert!(!talk.join(4, "", Membership::Talk));
        assert_eq!(talk.channel_listeners(1), BTreeSet::from([2, 3]));
        assert_eq!(talk.channel_listeners(2), BTreeSet::from([4]));
        talk.set_transmitting(2, true);
        assert_eq!(talk.channel_listeners(2), BTreeSet::from([1, 3, 4]));
        assert!(talk.channel_listeners(3).is_empty());
        assert_eq!(
            talk.player_channels(2),
            BTreeMap::from([("police", Membership::Radio), ("taxi", Membership::Talk)])
        );
        assert!(talk.leave(4, "taxi"));
        assert!(!talk.leave(4, "taxi"));
        talk.forget(2);
        assert!(talk.channel("taxi").is_none(), "an empty channel goes");
        assert_eq!(talk.channel_listeners(1), BTreeSet::from([3]));
        assert!(!talk.transmitting(2));
    }

    #[test]
    fn a_listener_mutes_or_turns_one_speaker_up_or_down() {
        let mut talk = Talk::default();
        assert!(!talk.muted(1, 2));
        assert_eq!(talk.volume(1, 2), DEFAULT_VOLUME);
        assert!(talk.set_muted(1, 2, true));
        assert!(talk.muted(1, 2));
        // One way only: the speaker still hears the listener.
        assert!(!talk.muted(2, 1));
        assert!(talk.set_volume(1, 3, 40));
        assert_eq!(talk.volume(1, 3), 40);
        assert!(!talk.set_volume(1, 3, MAX_VOLUME + 1));
        assert!(!talk.set_muted(4, 4, true), "not oneself");
        assert!(!talk.set_volume(0, 4, 50), "not nobody");
        // Back to the default: nothing is kept.
        assert!(talk.set_volume(1, 3, DEFAULT_VOLUME));
        assert_eq!(talk.hearing.len(), 1);
        talk.forget(2);
        assert!(!talk.muted(1, 2));
        assert!(talk.hearing.is_empty());
    }
}
