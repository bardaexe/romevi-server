// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' animations as the server keeps them: who is told, late joiners, and the ends.
use super::animation::Playing;
use super::{Book, Players};
use romevi_session::clip::Clip;
use romevi_session::order::Order;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A clip that plays for `duration` ms (-1: its own length), asked `ago` ms back by `resource`.
fn playing(resource: &str, duration: i32, ago: u64) -> Playing {
    Playing {
        dictionary: "amb@world".into(),
        clip: "idle".into(),
        body: Clip::script(1, 2, 0),
        ai_flags: 0,
        duration,
        since: Instant::now() - Duration::from_millis(ago),
        resource: resource.into(),
    }
}

/// The animation orders queued, as (game, player, playing or stopped).
fn taken(book: &mut Book) -> Vec<(u64, u64, bool)> {
    std::mem::take(&mut book.orders)
        .into_iter()
        .filter_map(|(game, order)| match order {
            Order::Animation(animation) => Some((game, animation.player, animation.clip.is_some())),
            _ => None,
        })
        .collect()
}

#[test]
fn an_animation_is_shown_in_every_game_in_the_world_and_to_late_ones() {
    let mut book = Book::default();
    book.spawned.extend([1, 2]);
    book.play(1, playing("dance", -1, 0));
    assert_eq!(taken(&mut book), [(1, 1, true), (2, 1, true)]);
    assert_eq!(book.playing(1), Some(("amb@world".into(), "idle".into())));
    // A game entering the world later is sent it, with how long it has played; its own
    // player's animation is not among them.
    book.play(3, playing("dance", -1, 0));
    taken(&mut book);
    book.show_animations(3);
    assert_eq!(taken(&mut book), [(3, 1, true)]);
    // Stopped: every game is told; a second stop has nothing to stop.
    assert!(book.stop_animation(1));
    assert_eq!(taken(&mut book), [(1, 1, false), (2, 1, false)]);
    assert!(!book.stop_animation(1));
    assert!(taken(&mut book).is_empty());
}

#[test]
fn an_animation_ends_with_its_duration_and_its_resource() {
    let mut book = Book::default();
    book.spawned.extend([1, 2]);
    book.play(1, playing("dance", 500, 1000));
    book.play(2, playing("emotes", -1, 0));
    taken(&mut book);
    // Its duration passed: not playing, and not sent to a game that comes later.
    assert_eq!(book.playing(1), None);
    book.show_animations(4);
    assert_eq!(taken(&mut book), [(4, 2, true)]);
    // Its resource stopped: it stops in every game.
    book.stop_animations_of("emotes");
    assert_eq!(taken(&mut book), [(1, 2, false), (2, 2, false)]);
    assert_eq!(book.playing(2), None);
}

#[test]
fn a_player_who_spawns_again_or_leaves_stops_their_animation() {
    let players: Players = Arc::new(Mutex::new(Book::default()));
    super::spawned(&players, 1);
    super::spawned(&players, 2);
    players.lock().unwrap().play(1, playing("dance", -1, 0));
    players.lock().unwrap().orders.clear();
    super::spawned(&players, 1);
    let stopped = taken(&mut players.lock().unwrap());
    assert!(stopped.contains(&(2, 1, false)), "{stopped:?}");
    players.lock().unwrap().play(2, playing("dance", -1, 0));
    players.lock().unwrap().orders.clear();
    super::left(&players, 2);
    let stopped = taken(&mut players.lock().unwrap());
    assert_eq!(stopped, [(1, 2, false)]);
}
