// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whose phone it is, where the phone's own apps say so (`romevi_game::phone::set_owner`): the
//! name the server gives, and the picture it names or else the portrait of the player's own look,
//! made as the character switcher makes its portraits. A look is photographed once it has been the
//! same for a moment ([`STILL`]), so a player at a wardrobe is not photographed at every piece.

use std::time::{Duration, Instant};

use romevi_game::phone::OwnerPicture;
use romevi_session::Look;
use romevi_session::phone::apps::Owner;

use super::switcher::Switcher;
use crate::game::Game;

/// How long a look has to be the same before its portrait is made.
const STILL: Duration = Duration::from_secs(5);
/// How often the look and the pictures are looked at.
const EVERY: Duration = Duration::from_secs(1);

/// The look the player has, and since when.
#[derive(Default)]
struct Still(Option<(Look, Instant)>);

impl Still {
    /// The look `now` is seen at, once it has been that for [`STILL`].
    fn look(&mut self, look: Option<Look>, now: Instant) -> Option<Look> {
        let look = look?;
        match &self.0 {
            Some((had, since)) if *had == look => {
                (now.saturating_duration_since(*since) >= STILL).then_some(look)
            }
            _ => {
                self.0 = Some((look, now));
                None
            }
        }
    }
}

#[derive(Default)]
pub(super) struct PhoneOwner {
    /// As the server says it; none from one that does not.
    said: Option<Owner>,
    still: Still,
    looked: Option<Instant>,
    /// What the phone was given last.
    shown: (Option<String>, Option<OwnerPicture>),
}

impl PhoneOwner {
    pub(super) fn receive(&mut self, owner: Owner) {
        self.said = Some(owner);
        self.looked = None;
    }

    /// The session was taken back: the phone is nobody's.
    pub(super) fn clear(&mut self) {
        *self = Self::default();
        give(None, None);
    }

    /// One frame on a server.
    pub(super) fn step(
        &mut self,
        game: &Game,
        switcher: &mut Switcher,
        in_world: bool,
        now: Instant,
    ) {
        let lately = |at: Instant| now.saturating_duration_since(at) < EVERY;
        if !in_world || self.looked.is_some_and(lately) {
            return;
        }
        self.looked = Some(now);
        let sent = self
            .said
            .as_ref()
            .and_then(|owner| owner.picture.as_deref());
        let picture = if let Some(name) = sent {
            switcher.owner_looks(None);
            let key = romevi_game::phone::picture_key(name);
            romevi_game::phone::picture_ready(key).then_some(OwnerPicture::Sent(key))
        } else {
            let look = self.still.look(crate::world::look::current(), now);
            switcher.owner_looks(look);
            let made = switcher.owner_picture(game);
            made.map(|(key, texture)| OwnerPicture::Made(key, texture))
        };
        let name = self
            .said
            .as_ref()
            .map(|owner| owner.name.clone())
            .filter(|name| !name.is_empty());
        if self.shown != (name.clone(), picture) {
            give(name.as_deref(), picture);
            self.shown = (name, picture);
        }
    }
}

fn give(name: Option<&str>, picture: Option<OwnerPicture>) {
    if let Err(why) = romevi_game::phone::set_owner(name, picture) {
        tracing::warn!("phone: the owner's name is not shown: {why}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(model: u64) -> Look {
        Look {
            model,
            pieces: vec![1, 2],
            variants: Vec::new(),
            height: 0,
        }
    }

    #[test]
    fn a_look_counts_once_it_has_been_the_same_for_a_moment() {
        let start = Instant::now();
        let mut still = Still::default();
        assert_eq!(still.look(Some(look(1)), start), None);
        assert_eq!(still.look(Some(look(1)), start + STILL / 2), None);
        assert_eq!(still.look(Some(look(1)), start + STILL), Some(look(1)));
        // Another look: its own moment, and nothing of the last meanwhile.
        assert_eq!(still.look(Some(look(2)), start + STILL), None);
        assert_eq!(still.look(Some(look(2)), start + STILL * 2), Some(look(2)));
        assert_eq!(still.look(None, start + STILL * 2), None);
    }
}
