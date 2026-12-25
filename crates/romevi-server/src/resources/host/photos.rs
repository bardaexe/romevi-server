// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Photos of players' games (`player:TakePhoto`, `romevi_session::photo`): the host orders the
//! photo from the game, naming the resource and its reason; the player's game takes it only if
//! the player allowed it on their PC. The host puts its parts together and hands the photo to the
//! script. Only a photo the server asked for is taken, from the game it asked; parts out of turn
//! drop it.

use super::Host;
use romevi_session::{
    Order,
    capture::{NOT_ALLOWED, NOT_ASKABLE},
    photo::{Assembly, Failed, MAX_WHY, Part},
};

/// The most photos waited on per player; past it, the oldest one asked for goes (it fails when
/// its time is up).
const MOST_PER_PLAYER: usize = 16;

impl Host {
    /// A script's photo `id` of `player`'s game, at most `width` wide, for `resource` with its
    /// `reason`: ordered from the game.
    pub(super) fn photo(
        &mut self,
        player: u64,
        id: u64,
        width: u32,
        (resource, reason): (String, String),
    ) {
        let order = Order::Photo(romevi_session::photo::Ask {
            id,
            width,
            resource,
            reason,
        });
        if !self.enqueue(player, order) {
            self.runtime.photo_result(
                player,
                id,
                Err("the player is not on the server".to_owned()),
            );
            return;
        }
        let waiting = self.photos.entry(player).or_default();
        if waiting.len() >= MOST_PER_PLAYER {
            waiting.remove(0);
        }
        waiting.push(Assembly::new(id));
    }

    /// A part of a photo from `source`'s game.
    pub(super) fn photo_part(&mut self, source: u64, part: &Part) {
        let Some(waiting) = self.photos.get_mut(&source) else {
            return;
        };
        let Some(at) = waiting.iter().position(|photo| photo.id() == part.id) else {
            return;
        };
        let result = match waiting[at].add(part) {
            Ok(None) => return,
            Ok(Some(photo)) => Ok(romevi_script::Photo {
                width: photo.width,
                height: photo.height,
                png: photo.png,
            }),
            Err(why) => Err(format!("the player's game sent a broken photo ({why})")),
        };
        waiting.remove(at);
        self.runtime.photo_result(source, part.id, result);
    }

    /// `source`'s game could not take a photo the server asked for.
    pub(super) fn photo_failed(&mut self, source: u64, failed: &Failed) {
        let Some(waiting) = self.photos.get_mut(&source) else {
            return;
        };
        let Some(at) = waiting.iter().position(|photo| photo.id() == failed.id) else {
            return;
        };
        waiting.remove(at);
        self.runtime
            .photo_result(source, failed.id, Err(refusal(&failed.why)));
    }
}

/// What a script hears of a game's refusal: the player's consent in its own words, anything
/// else as the game said it.
fn refusal(why: &str) -> String {
    match why {
        NOT_ALLOWED => "the player did not allow screenshots".to_owned(),
        NOT_ASKABLE => "the player's launcher keeps no answers about screenshots".to_owned(),
        why => {
            let why: String = why
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_WHY)
                .collect();
            format!("the player's game could not take the photo: {why}")
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::resources::tests::{Fixture, player};
    use romevi_session::{Order, photo};

    /// The resource and reason the tests' photos are asked with.
    fn words() -> (String, String) {
        ("gallery".into(), "for the gallery".into())
    }

    #[test]
    fn the_players_refusal_is_told_in_plain_words() {
        assert_eq!(
            super::refusal(romevi_session::capture::NOT_ALLOWED),
            "the player did not allow screenshots"
        );
        assert!(super::refusal("HDR\n").ends_with("photo: HDR"));
    }

    /// A PNG's first bytes, and some more.
    fn png() -> Vec<u8> {
        let mut bytes = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];
        bytes.extend_from_slice(&[1; 100]);
        bytes
    }

    #[test]
    fn a_photo_is_ordered_from_the_game_and_only_its_own_parts_are_taken() {
        let fixture = Fixture::new();
        let mut host = fixture.host(&[]);
        host.players(vec![player(1), player(2)]);
        host.photo(1, 40, 320, words());
        let asked = photo::Ask {
            id: 40,
            width: 320,
            resource: "gallery".into(),
            reason: "for the gallery".into(),
        };
        assert!(
            host.queues[&1]
                .iter()
                .any(|order| *order == Order::Photo(asked.clone()))
        );
        let parts = photo::parts(40, 320, 180, &png()).unwrap();
        // Another player's game, or a photo nobody asked for, is not taken.
        host.photo_part(2, &parts[0]);
        let mut other = parts[0].clone();
        other.id = 41;
        host.photo_part(1, &other);
        assert_eq!(host.photos[&1].len(), 1);
        // The asking game's last part ends it.
        host.photo_part(1, &parts[0]);
        assert!(host.photos[&1].is_empty());
        // A failure ends it too; a player who leaves takes theirs with them.
        host.photo(1, 42, 320, words());
        host.photo_failed(
            1,
            &photo::Failed {
                id: 42,
                why: "HDR".into(),
            },
        );
        assert!(host.photos[&1].is_empty());
        host.photo(2, 43, 320, words());
        host.players(vec![player(1)]);
        assert!(!host.photos.contains_key(&2));
    }
}
