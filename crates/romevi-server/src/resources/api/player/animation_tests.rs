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
        ik_flags: 0,
        blend_in_ms: 125,
        blend_out_ms: 125,
        filter: 0,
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
fn a_late_joiner_is_sent_an_animation_s_bone_filter() {
    let mut book = Book::default();
    book.spawned.extend([1]);
    book.play(
        1,
        Playing {
            filter: 0x0F11_7E25,
            ..playing("dance", -1, 0)
        },
    );
    std::mem::take(&mut book.orders);
    book.show_animations(2);
    let filters: Vec<u32> = std::mem::take(&mut book.orders)
        .into_iter()
        .filter_map(|(_, order)| match order {
            Order::Animation(animation) => Some(animation.filter),
            _ => None,
        })
        .collect();
    assert_eq!(filters, [0x0F11_7E25]);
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
    super::left(&players, 2, None);
    let stopped = taken(&mut players.lock().unwrap());
    assert_eq!(stopped, [(1, 2, false)]);
}

#[test]
fn play_animation_checks_its_options_and_orders_every_game_with_them() {
    use super::tests::{Fixture, player, run, seen, taken, turn};
    let fixture = Fixture::new(
        r#"
        Command.Register('wave', function()
            local one = Player.Get(1)
            local function refused(options)
                return not pcall(one.PlayAnimation, one, 'gestures', 'wave', options)
            end
            seen('checked', refused({ blendInDuration = -1 }), refused({ blendOutDuration = 10001 }),
                refused({ blendInDuration = 0.5 }), refused({ ikFlags = -1 }),
                refused({ upperBody = true }))
            -- The game's longest names fit (120 and 108 characters); one more does not.
            seen('long', one:PlayAnimation(string.rep('d', 120), string.rep('c', 108)),
                (pcall(one.PlayAnimation, one, string.rep('d', 129), 'wave')))
            one:PlayAnimation('gestures', 'wave', { aiFlags = 1, ikFlags = 0x8000, blendInDuration = 250 })
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    super::spawned(&host.book, 1);
    turn(&mut host);
    run(&mut host, "wave");
    assert_eq!(
        seen(&mut host),
        [
            vec![
                serde_json::json!("checked"),
                serde_json::json!(true),
                serde_json::json!(true),
                serde_json::json!(true),
                serde_json::json!(true),
                serde_json::json!(true)
            ],
            vec![
                serde_json::json!("long"),
                serde_json::json!(true),
                serde_json::json!(false)
            ],
        ]
    );
    let orders = taken(&mut host, 1, "animation");
    let last = &orders.last().expect("an animation order")[0];
    assert_eq!(last["aiFlags"], 1);
    assert_eq!(last["ikFlags"], 0x8000);
    // Given, and left to its default: what the game's own scripts give most.
    assert_eq!(last["blendInMs"], 250);
    assert_eq!(last["blendOutMs"], romevi_session::clip::DEFAULT_BLEND_MS);
}

#[test]
fn play_animation_hashes_a_named_bone_filter_and_passes_a_hash_as_it_is() {
    use super::tests::{Fixture, player, run, seen, taken, turn};
    let fixture = Fixture::new(
        r#"
        Command.Register('wave', function()
            local one = Player.Get(1)
            local function refused(filter)
                return not pcall(one.PlayAnimation, one, 'gestures', 'wave', { filter = filter })
            end
            seen('checked', refused(true), refused(''), refused(0.5), refused(0x100000000),
                refused(string.rep('f', 65)))
            one:PlayAnimation('gestures', 'wave', { filter = 'test_filter' })
            one:PlayAnimation('gestures', 'wave', { filter = -1 })
            one:PlayAnimation('gestures', 'wave')
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    super::spawned(&host.book, 1);
    turn(&mut host);
    run(&mut host, "wave");
    let yes = serde_json::json!(true);
    assert_eq!(
        seen(&mut host),
        [vec![
            serde_json::json!("checked"),
            yes.clone(),
            yes.clone(),
            yes.clone(),
            yes.clone(),
            yes
        ]]
    );
    let filters: Vec<serde_json::Value> = taken(&mut host, 1, "animation")
        .iter()
        .map(|order| order[0]["filter"].clone())
        .collect();
    assert_eq!(
        filters,
        [
            serde_json::json!(romevi_natives::joaat("test_filter")),
            serde_json::json!(u32::MAX),
            serde_json::json!(0)
        ]
    );
}
