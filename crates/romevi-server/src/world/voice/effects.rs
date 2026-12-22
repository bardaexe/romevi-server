// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Voice effects as resources set them: named definitions (`romevi_session::voice_effect`), and
//! where each applies: a channel, a speaker, a listener, or one listener and one speaker. Pure
//! data: the relay asks it, for each frame and listener, which one effect plays. Nothing plays
//! unless a resource defined an effect and assigned it.
use romevi_session::Order;
use romevi_session::voice_effect::{MAX_EFFECTS, NO_EFFECT, VoiceEffect, VoiceEffects};
use std::collections::BTreeMap;

use super::valid_name;

/// The most channels that have an effect at once.
pub(crate) const MAX_CHANNEL_EFFECTS: usize = 1024;

/// Why a definition or an assignment was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// The name or a number is out of bounds, there is no effect of that name, or the players
    /// are not two different ones.
    Invalid,
    /// As many as the server keeps are there already.
    Full,
}

/// Which voices a listener's effect is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Those heard near.
    Near,
    /// Those on channels too.
    All,
}

impl Scope {
    /// Its name in the scripting API.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Near => "near",
            Self::All => "all",
        }
    }

    /// The scope a script names.
    pub(crate) fn named(name: &str) -> Option<Self> {
        match name {
            "near" => Some(Self::Near),
            "all" => Some(Self::All),
            _ => None,
        }
    }
}

/// How one listener hears one speaker near, whatever else is set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pair {
    /// Without any effect.
    Plain,
    /// Through this one.
    Named(String),
}

/// Every effect and assignment. An assignment keeps the effect's name: once the effect is
/// removed it plays nothing, and it counts again when an effect of that name exists again.
#[derive(Default)]
pub(crate) struct Effects {
    defined: BTreeMap<String, VoiceEffect>,
    channels: BTreeMap<String, String>,
    speakers: BTreeMap<u64, String>,
    listeners: BTreeMap<u64, (String, Scope)>,
    /// By listener, then speaker.
    pairs: BTreeMap<(u64, u64), Pair>,
}

impl Effects {
    /// Effect `name` is `effect` from now on, under the id it has or the lowest free one
    /// (whatever id `effect` says).
    pub(crate) fn define(&mut self, name: &str, effect: VoiceEffect) -> Result<(), Refused> {
        if !valid_name(name) {
            return Err(Refused::Invalid);
        }
        let id = match self.defined.get(name) {
            Some(known) => known.id,
            None => self.free_id().ok_or(Refused::Full)?,
        };
        let effect = VoiceEffect { id, ..effect }
            .checked()
            .map_err(|_| Refused::Invalid)?;
        self.defined.insert(name.to_owned(), effect);
        Ok(())
    }

    fn free_id(&self) -> Option<u8> {
        (1..=MAX_EFFECTS).find(|id| self.defined.values().all(|effect| effect.id != *id))
    }

    /// Takes effect `name` away; whether there was one.
    pub(crate) fn remove(&mut self, name: &str) -> bool {
        self.defined.remove(name).is_some()
    }

    /// Every effect, by name.
    pub(crate) fn defined(&self) -> &BTreeMap<String, VoiceEffect> {
        &self.defined
    }

    /// Whether no effect is defined: every voice is plain.
    pub(crate) fn is_empty(&self) -> bool {
        self.defined.is_empty()
    }

    /// The whole table as every game gets it, in the order of the ids.
    pub(crate) fn order(&self) -> Order {
        let mut effects: Vec<VoiceEffect> = self.defined.values().copied().collect();
        effects.sort_unstable_by_key(|effect| effect.id);
        Order::VoiceEffects(VoiceEffects { effects })
    }

    /// Refuses a name no effect has.
    fn known(&self, name: &str) -> Result<String, Refused> {
        match self.defined.contains_key(name) {
            true => Ok(name.to_owned()),
            false => Err(Refused::Invalid),
        }
    }

    /// Voices heard on `channel` play through effect `name` (none: as they are), whether the
    /// channel has members or not.
    pub(crate) fn set_channel(&mut self, channel: &str, name: Option<&str>) -> Result<(), Refused> {
        let Some(name) = name else {
            self.channels.remove(channel);
            return Ok(());
        };
        let name = self.known(name)?;
        if !valid_name(channel) {
            return Err(Refused::Invalid);
        }
        if self.channels.len() >= MAX_CHANNEL_EFFECTS && !self.channels.contains_key(channel) {
            return Err(Refused::Full);
        }
        self.channels.insert(channel.to_owned(), name);
        Ok(())
    }

    /// Player `speaker`'s voice, heard near, plays through effect `name` (none: as it is).
    pub(crate) fn set_speaker(&mut self, speaker: u64, name: Option<&str>) -> Result<(), Refused> {
        let Some(name) = name else {
            self.speakers.remove(&speaker);
            return Ok(());
        };
        let name = self.known(name)?;
        self.speakers.insert(speaker, name);
        Ok(())
    }

    /// The voices in `scope` play through the effect for player `listener` (none: as they are).
    pub(crate) fn set_listener(
        &mut self,
        listener: u64,
        effect: Option<(&str, Scope)>,
    ) -> Result<(), Refused> {
        let Some((name, scope)) = effect else {
            self.listeners.remove(&listener);
            return Ok(());
        };
        let name = self.known(name)?;
        self.listeners.insert(listener, (name, scope));
        Ok(())
    }

    /// How `listener` hears `speaker` near, whatever else is set (none: as the rest says).
    pub(crate) fn set_pair(
        &mut self,
        listener: u64,
        speaker: u64,
        pair: Option<Pair>,
    ) -> Result<(), Refused> {
        if listener == speaker || listener == 0 || speaker == 0 {
            return Err(Refused::Invalid);
        }
        let Some(pair) = pair else {
            self.pairs.remove(&(listener, speaker));
            return Ok(());
        };
        if let Pair::Named(name) = &pair {
            self.known(name)?;
        }
        self.pairs.insert((listener, speaker), pair);
        Ok(())
    }

    /// `name`, while an effect has it.
    fn live<'a>(&self, name: &'a str) -> Option<&'a str> {
        self.defined.contains_key(name).then_some(name)
    }

    /// Channel `channel`'s effect.
    pub(crate) fn channel(&self, channel: &str) -> Option<&str> {
        self.live(self.channels.get(channel)?)
    }

    /// Player `speaker`'s own effect.
    pub(crate) fn speaker(&self, speaker: u64) -> Option<&str> {
        self.live(self.speakers.get(&speaker)?)
    }

    /// Player `listener`'s effect, and for which voices.
    pub(crate) fn listener(&self, listener: u64) -> Option<(&str, Scope)> {
        let (name, scope) = self.listeners.get(&listener)?;
        Some((self.live(name)?, *scope))
    }

    /// What is set for `listener` hearing `speaker` near.
    pub(crate) fn pair(&self, listener: u64, speaker: u64) -> Option<&Pair> {
        self.pairs
            .get(&(listener, speaker))
            .filter(|pair| match pair {
                Pair::Plain => true,
                Pair::Named(name) => self.live(name).is_some(),
            })
    }

    /// The effect `listener` hears `speaker` through near: the pair's, else the listener's,
    /// else the speaker's.
    pub(crate) fn named_near(&self, listener: u64, speaker: u64) -> Option<&str> {
        match self.pair(listener, speaker) {
            Some(Pair::Plain) => None,
            Some(Pair::Named(name)) => Some(name),
            None => self
                .listener(listener)
                .map(|(name, _)| name)
                .or_else(|| self.speaker(speaker)),
        }
    }

    /// The effect `listener` hears voices on `channel` through: the listener's when it is for
    /// every voice, else the channel's.
    pub(crate) fn named_on(&self, listener: u64, channel: &str) -> Option<&str> {
        self.listener(listener)
            .filter(|(_, scope)| *scope == Scope::All)
            .map(|(name, _)| name)
            .or_else(|| self.channel(channel))
    }

    /// The id a frame carries for the effect `name`.
    fn id(&self, name: Option<&str>) -> u8 {
        name.and_then(|name| self.defined.get(name))
            .map_or(NO_EFFECT, |effect| effect.id)
    }

    /// The id of [`Effects::named_near`].
    pub(crate) fn heard_near(&self, listener: u64, speaker: u64) -> u8 {
        self.id(self.named_near(listener, speaker))
    }

    /// The id of [`Effects::named_on`].
    pub(crate) fn heard_on(&self, listener: u64, channel: &str) -> u8 {
        self.id(self.named_on(listener, channel))
    }

    /// Player `id` left the server: what was set for them, either side of a pair, goes.
    pub(crate) fn forget(&mut self, id: u64) {
        self.speakers.remove(&id);
        self.listeners.remove(&id);
        self.pairs
            .retain(|(listener, speaker), _| *listener != id && *speaker != id);
    }
}

#[cfg(test)]
#[path = "effects_tests.rs"]
mod tests;
