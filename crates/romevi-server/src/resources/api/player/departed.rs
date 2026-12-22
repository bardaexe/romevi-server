// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players who left, kept a while: a hit or a death reported after its player left still
//! names them to the resources (the attacker of `Player.OnDamaged` and `Ped.OnDamaged`, the
//! killer of `Player.OnDied` and `Ped.OnDied`: a player who left, their name and account kept).
//! The class files read them with the `playerLeft` primitive.
use super::{Players, account_word, book, player_id};
use crate::world::fights::KILL_CREDIT;
use romevi_script::{ScriptPlayer, mlua};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

/// How long a player who left is kept. A death is credited to the last player who hit within
/// [`KILL_CREDIT`] before it, so their killer left at most that long before; the rest is room for
/// the death's report to reach the resources.
pub(super) const KEPT: Duration = Duration::from_secs(60);

const _: () = assert!(KEPT.as_secs() >= KILL_CREDIT.as_secs());

/// A player who left: what a resource's object of them still reads.
#[derive(Debug)]
struct Gone {
    name: String,
    account: Option<String>,
    left: Instant,
}

/// The players who left in the last [`KEPT`], by id (ids are never reused while the server runs).
#[derive(Debug, Default)]
pub(super) struct Departed {
    players: BTreeMap<u64, Gone>,
}

impl Departed {
    /// `player` left at `now`. Those who left [`KEPT`] or longer before are forgotten.
    pub(super) fn left(&mut self, player: &ScriptPlayer, now: Instant) {
        self.players
            .retain(|_, gone| now.saturating_duration_since(gone.left) < KEPT);
        let gone = Gone {
            name: player.name.clone(),
            account: player.account.clone(),
            left: now,
        };
        self.players.insert(player.id, gone);
    }

    /// The name and the account of player `id`, when they left and are still kept.
    pub(super) fn named(&self, id: u64) -> Option<(&str, Option<&str>)> {
        self.players
            .get(&id)
            .map(|gone| (gone.name.as_str(), gone.account.as_deref()))
    }
}

/// Add `playerLeft(id)` to `primitives`: the name and the account (`account:<id>`) of player
/// `id` when they left a short while ago; nothing otherwise.
pub(super) fn primitives(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let book_of = Arc::clone(players);
    primitives.set(
        "playerLeft",
        lua.create_function(move |_, player: i64| {
            let book = book(&book_of);
            Ok(match book.departed.named(player_id(player)) {
                Some((name, account)) => (Some(name.to_owned()), account_word(account)),
                None => (None, None),
            })
        })?,
    )
}

#[cfg(test)]
mod tests {
    use super::{Departed, KEPT};
    use crate::resources::api::player::tests::player;
    use std::time::{Duration, Instant};

    #[test]
    fn a_player_who_left_is_named_until_kept_long_enough() {
        let (start, mut departed) = (Instant::now(), Departed::default());
        departed.left(&player(1), start);
        departed.left(&player(2), start + Duration::from_secs(1));
        assert_eq!(departed.named(1), Some(("p1", Some("acc1"))));
        assert_eq!(departed.named(2), Some(("p2", Some("acc2"))));
        assert_eq!(departed.named(3), None);
        // Another leaving once the first was kept long enough: the first goes, the second stays.
        departed.left(&player(3), start + KEPT);
        assert_eq!(departed.named(1), None);
        assert_eq!(departed.named(2), Some(("p2", Some("acc2"))));
        assert_eq!(departed.named(3), Some(("p3", Some("acc3"))));
    }
}
