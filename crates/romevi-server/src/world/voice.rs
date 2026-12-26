// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What scripts decide about voice: named ranges (how far a voice carries), each player's
//! range, channels whose members hear each other wherever they are, and how one listener hears
//! one speaker (muted, or louder or quieter), how loud one listener hears one channel, and who
//! is talking (their voice reached the relay in the last [`TALKING_HANG`]), and through which
//! effect each voice is heard ([`effects`]). Pure data, the time passed in: the voice relay asks
//! it who a speaker reaches, how loud and through what.
use romevi_session::datagram::voice::{DEFAULT_VOLUME, MAX_VOLUME};
use romevi_session::voice_effect::NO_EFFECT;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

pub(crate) mod effects;
pub(crate) mod playback;

/// How long after their last frame a speaker still counts as talking: the gaps between words
/// are not a stop.
pub(crate) const TALKING_HANG: Duration = Duration::from_millis(300);

/// The event that tells the resources a player started or stopped talking: `[player, talking]`.
pub(crate) const TALKING: &str = "romevi:voiceTalking";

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
    /// By listener, then channel: how loud they hear it, in percent; only those a resource set
    /// to other than the default.
    channel_volumes: BTreeMap<(u64, String), u8>,
    /// Who is talking: when the relay last took a frame of theirs.
    talking: BTreeMap<u64, Instant>,
    /// Who lets the server record their voice, and the connection their game said it on: on any other
    /// it does not count.
    recordable: BTreeMap<u64, u64>,
    /// The voice effects, and where each applies.
    pub(crate) effects: effects::Effects,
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

    /// The channels `speaker`'s voice goes to when they talk: those they are in to `talk`, and
    /// those they are on the `radio` of while transmitting.
    pub(crate) fn heard_channels(&self, speaker: u64) -> Vec<&str> {
        let transmitting = self.transmitting(speaker);
        self.channels
            .iter()
            .filter(|(_, members)| match members.get(&speaker) {
                Some(Membership::Talk) => true,
                Some(Membership::Radio) => transmitting,
                Some(Membership::Listen) | None => false,
            })
            .map(|(name, _)| name.as_str())
            .collect()
    }

    /// `listener` hears channel `name` at `percent` (0 to [`MAX_VOLUME`]), in it or not. False
    /// when either is out of bounds or the listener is none.
    pub(crate) fn set_channel_volume(&mut self, listener: u64, name: &str, percent: u8) -> bool {
        if listener == 0 || !valid_name(name) || percent > MAX_VOLUME {
            return false;
        }
        let key = (listener, name.to_owned());
        if percent == DEFAULT_VOLUME {
            self.channel_volumes.remove(&key);
        } else {
            self.channel_volumes.insert(key, percent);
        }
        true
    }

    /// How loud `listener` hears channel `name`, in percent.
    pub(crate) fn channel_volume(&self, listener: u64, name: &str) -> u8 {
        self.channel_volumes
            .get(&(listener, name.to_owned()))
            .copied()
            .unwrap_or(DEFAULT_VOLUME)
    }

    /// Every channel volume a resource set for `listener`, by channel.
    pub(crate) fn channel_volumes(&self, listener: u64) -> BTreeMap<&str, u8> {
        self.channel_volumes
            .iter()
            .filter(|((owner, _), _)| *owner == listener)
            .map(|((_, name), percent)| (name.as_str(), *percent))
            .collect()
    }

    /// How loud `listener` hears `speaker` on a channel: their pair volume times the loudest
    /// channel volume among the channels the speaker is heard on and the listener is in, over
    /// 100, at most [`MAX_VOLUME`]. The pair volume alone when they share none.
    pub(crate) fn channel_hearing(&self, listener: u64, speaker: u64) -> u8 {
        let pair = u32::from(self.volume(listener, speaker));
        let Some((_, channel)) = self.counting_channel(listener, speaker) else {
            return pair as u8;
        };
        let product = pair * u32::from(channel) / u32::from(DEFAULT_VOLUME);
        product.min(u32::from(MAX_VOLUME)) as u8
    }

    /// The channel that counts when `listener` hears `speaker` on one: the loudest for the
    /// listener among those the speaker is heard on and the listener is in (the first by name
    /// when several are as loud), and that volume. None when they share none.
    fn counting_channel(&self, listener: u64, speaker: u64) -> Option<(&str, u8)> {
        self.heard_channels(speaker)
            .into_iter()
            .filter(|name| {
                self.channels
                    .get(*name)
                    .is_some_and(|members| members.contains_key(&listener))
            })
            .map(|name| (name, self.channel_volume(listener, name)))
            // Backwards by name, since the last of the loudest is the one taken.
            .rev()
            .max_by_key(|(_, volume)| *volume)
    }

    /// The id of the effect `listener` hears `speaker` through on a channel (the one that
    /// counts for them), or `NO_EFFECT`.
    pub(crate) fn channel_effect(&self, listener: u64, speaker: u64) -> u8 {
        self.counting_channel(listener, speaker)
            .map_or(NO_EFFECT, |(name, _)| self.effects.heard_on(listener, name))
    }

    /// The relay took a frame of `speaker`'s at `now`: whether they just started talking.
    pub(crate) fn heard(&mut self, speaker: u64, now: Instant) -> bool {
        self.talking.insert(speaker, now).is_none()
    }

    /// Those whose last frame is [`TALKING_HANG`] old at `now`: they stopped talking.
    pub(crate) fn quiet(&mut self, now: Instant) -> Vec<u64> {
        let stopped: Vec<u64> = self
            .talking
            .iter()
            .filter(|(_, last)| now.saturating_duration_since(**last) >= TALKING_HANG)
            .map(|(id, _)| *id)
            .collect();
        for id in &stopped {
            self.talking.remove(id);
        }
        stopped
    }

    /// Whether player `id` is talking.
    pub(crate) fn is_talking(&self, id: u64) -> bool {
        self.talking.contains_key(&id)
    }

    /// Everyone talking, by id.
    pub(crate) fn talking(&self) -> Vec<u64> {
        self.talking.keys().copied().collect()
    }

    /// Player `id`'s game said on `connection` whether their voice may be recorded.
    pub(crate) fn recordable(&mut self, id: u64, connection: u64, on: bool) {
        if on {
            self.recordable.insert(id, connection);
        } else {
            self.recordable.remove(&id);
        }
    }

    /// Whether what player `id` says on `connection` may be recorded: only while their game says so
    /// there, so a game that comes back on a new connection has to say it anew.
    pub(crate) fn may_record(&self, id: u64, connection: u64) -> bool {
        self.recordable.get(&id) == Some(&connection)
    }

    /// Player `id` left the server: everything about them goes.
    pub(crate) fn forget(&mut self, id: u64) {
        self.recordable.remove(&id);
        self.hearing
            .retain(|(listener, speaker), _| *listener != id && *speaker != id);
        self.channel_volumes
            .retain(|(listener, _), _| *listener != id);
        self.talking.remove(&id);
        self.effects.forget(id);
        self.choices.remove(&id);
        self.channels.retain(|_, members| {
            members.remove(&id);
            !members.is_empty()
        });
    }
}

#[cfg(test)]
mod recordable_tests {
    use super::Talk;

    #[test]
    fn a_voice_may_be_recorded_only_on_the_connection_that_said_so() {
        let mut talk = Talk::default();
        assert!(!talk.may_record(7, 1), "nobody until said");
        talk.recordable(7, 1, true);
        assert!(talk.may_record(7, 1) && !talk.may_record(8, 1));
        assert!(
            !talk.may_record(7, 2),
            "the game came back: not until said anew"
        );
        talk.recordable(7, 2, true);
        talk.recordable(7, 2, false);
        assert!(!talk.may_record(7, 2), "taken back");
        talk.recordable(7, 2, true);
        talk.forget(7);
        assert!(!talk.may_record(7, 2), "gone with the player");
    }
}

#[cfg(test)]
mod talking_tests;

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
