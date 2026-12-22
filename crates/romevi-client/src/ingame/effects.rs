// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the resources' in-game functions do to this player, said to the server
//! (`script.effect`): the server reads most of it from the functions' text, but not a native
//! reached through a name the code makes up. It takes the word only for a resource whose code
//! runs here.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Instant;

use romevi_natives::Native;
use romevi_natives::effects::Effects;
use romevi_session::guard::EFFECT_AGAIN;
use romevi_session::packet::ToServer;

/// What was said of each resource, and since when it counts.
#[derive(Default)]
struct Said(BTreeMap<String, (Instant, Effects)>);

static SAID: Mutex<Said> = Mutex::new(Said(BTreeMap::new()));

impl Said {
    /// Code of `resource` had `effects` at `now`: the word for the server, when it is news.
    fn note(&mut self, resource: &str, effects: Effects, now: Instant) -> Option<ToServer> {
        if effects.is_none() {
            return None;
        }
        // Resources that stopped long ago are not kept.
        self.0
            .retain(|_, (since, _)| now.duration_since(*since) < EFFECT_AGAIN);
        let (_, said) = self
            .0
            .entry(resource.to_owned())
            .or_insert((now, Effects::NONE));
        let all = said.and(effects);
        if all == *said {
            return None;
        }
        *said = all;
        Some(ToServer::ScriptEffect {
            resource: resource.to_owned(),
            effects: all.0,
        })
    }
}

/// An in-game function of `resource` runs `native` now.
pub(super) fn ran(resource: &str, native: &Native) {
    let news = SAID
        .lock()
        .ok()
        .and_then(|mut said| said.note(resource, native.effects(), Instant::now()));
    if let Some(news) = news {
        super::mailbox::said(vec![news], Vec::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn an_effect_is_said_once_and_again_while_it_goes_on() {
        let start = Instant::now();
        let mut said = Said::default();
        let bits = |packet: Option<ToServer>| match packet {
            Some(ToServer::ScriptEffect { effects, .. }) => Some(Effects(effects)),
            _ => None,
        };
        let moves = Effects::MOVES;
        assert_eq!(bits(said.note("a", moves, start)), Some(moves));
        assert_eq!(bits(said.note("a", moves, start)), None);
        assert_eq!(bits(said.note("a", Effects::NONE, start)), None);
        let both = moves.and(Effects::HEALTH);
        assert_eq!(bits(said.note("a", Effects::HEALTH, start)), Some(both));
        assert_eq!(bits(said.note("b", moves, start)), Some(moves));
        let later = start + EFFECT_AGAIN - Duration::from_millis(1);
        assert_eq!(bits(said.note("a", moves, later)), None);
        assert_eq!(
            bits(said.note("a", moves, start + EFFECT_AGAIN)),
            Some(moves)
        );
    }
}
