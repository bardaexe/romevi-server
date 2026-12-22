// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The character attribute ranks: the kept table alone, then a real resource in the resource
//! host on a server whose store keeps them per account.
use super::*;
use crate::resources::api::player::tests::{Fixture, player};
use crate::resources::host::Host;
use romevi_session::order::Order;
use serde_json::{Value, json};

/// A moment for the store's rows.
const NOW: i64 = 1_800_000_000;

fn told(order: Option<Order>) -> Option<Vec<(u8, u8)>> {
    match order? {
        Order::AttributeRanks(ranks) => Some(ranks.ranks),
        _ => None,
    }
}

#[test]
fn ranks_are_kept_saved_for_the_account_and_cleared() {
    let store = Store::memory().unwrap();
    store.save("a1", 30, 20, NOW).unwrap();
    let mut ranks = Ranks::default();
    ranks.joined(1, Some("a1"), store.load("a1").unwrap());
    assert_eq!(told(ranks.order(1, false)), Some(vec![(30, 20)]));
    assert_eq!(ranks.set(1, (31, Some(80)), Some(&store), NOW), Ok(true));
    assert_eq!(ranks.set(1, (31, Some(80)), Some(&store), NOW), Ok(false));
    assert_eq!(ranks.get(1, 31), Some(80));
    assert_eq!(store.load("a1").unwrap(), vec![(30, 20), (31, 80)]);
    assert_eq!(ranks.set(1, (30, None), Some(&store), NOW), Ok(true));
    assert_eq!(ranks.set(1, (31, None), Some(&store), NOW), Ok(true));
    assert!(store.load("a1").unwrap().is_empty());
    assert_eq!(ranks.get(1, 31), None);
    assert_eq!(ranks.order(1, false), None, "nothing kept: nothing sent");
    assert_eq!(
        told(ranks.order(1, true)),
        Some(vec![]),
        "the clear is told"
    );
    ranks.left(1);
    assert_eq!(ranks.set(1, (31, Some(1)), Some(&store), NOW), Err("gone"));
}

#[test]
fn a_player_without_an_account_has_ranks_for_this_visit_only() {
    let store = Store::memory().unwrap();
    let mut ranks = Ranks::default();
    ranks.joined(2, None, Vec::new());
    assert_eq!(ranks.order(2, false), None);
    assert_eq!(ranks.set(2, (5, Some(40)), None, NOW), Ok(true));
    assert_eq!(ranks.get(2, 5), Some(40));
    assert!(store.load("").unwrap().is_empty());
    // An account with no store to save in changes nothing.
    ranks.joined(3, Some("a3"), Vec::new());
    assert_eq!(ranks.set(3, (5, Some(40)), None, NOW), Err("storage"));
    assert_eq!(ranks.get(3, 5), None);
}

#[test]
fn stored_ranks_out_of_range_are_left_out() {
    let mut ranks = Ranks::default();
    ranks.joined(1, Some("a1"), vec![(41, 5), (2, 101), (40, 100)]);
    assert_eq!(told(ranks.order(1, false)), Some(vec![(40, 100)]));
}

const MODE: &str = r#"
    local function r(ok, why) return ok and 'ok' or why end
    Command.Register('set', function()
        local p = Player.Get(1)
        seen('set', r(p:SetAttributeRank(31, 80)), r(p:SetAttributeRank(30, 0)),
            p:GetAttributeRank(31), p:GetAttributeRank(33))
    end)
    Command.Register('clear', function()
        local p = Player.Get(1)
        seen('clear', r(p:ClearAttributeRank(30)), p:GetAttributeRank(30), p:GetAttributeRank(31))
    end)
    Command.Register('read', function()
        seen('read', Player.Get(1):GetAttributeRank(31))
    end)
    Command.Register('bad', function()
        local p = Player.Get(1)
        local function fails(f, ...) return (not pcall(f, p, ...)) end
        seen('bad', fails(p.SetAttributeRank, 41, 1), fails(p.SetAttributeRank, -1, 1),
            fails(p.SetAttributeRank, 1, 101), fails(p.SetAttributeRank, 1, 1.5),
            fails(p.GetAttributeRank, 0.5), fails(p.ClearAttributeRank, 41),
            fails(p.SetAttributeRank, 40, 100))
    end)
"#;

/// The attribute orders queued for player 1's game, and the queue emptied.
fn ranks_told(host: &mut Host) -> Vec<Vec<(u8, u8)>> {
    let queue = host.queues.get_mut(&1).map(std::mem::take);
    queue
        .unwrap_or_default()
        .into_iter()
        .filter_map(|order| told(Some(order)))
        .collect()
}

fn run(host: &mut Host, line: &str) -> Vec<Vec<Value>> {
    host.console(line).unwrap();
    let errors: Vec<String> = host.runtime.errors.iter().cloned().collect();
    assert!(errors.is_empty(), "{errors:#?}");
    host.outgoing();
    crate::resources::tests::seen(host)
}

#[test]
fn resources_set_ranks_the_game_is_told_and_the_account_keeps_them() {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let fixture = Fixture::new(MODE);
    let world = Some(std::sync::Arc::downgrade(&server.shared));
    let mut host = fixture.host(world.clone());
    host.players(vec![player(1)]);
    host.outgoing();
    assert!(
        ranks_told(&mut host).is_empty(),
        "nothing kept: nothing sent"
    );

    let seen = run(&mut host, "set");
    assert_eq!(
        seen,
        [vec![
            json!("set"),
            json!("ok"),
            json!("ok"),
            json!(80),
            Value::Null
        ]]
    );
    assert_eq!(
        ranks_told(&mut host),
        [vec![(31, 80)], vec![(30, 0), (31, 80)]]
    );
    run(&mut host, "set");
    assert!(
        ranks_told(&mut host).is_empty(),
        "the same ranks again: no order"
    );

    // A confirmed spawn tells the game again.
    crate::resources::api::player::spawned(&host.book, 1);
    host.outgoing();
    assert_eq!(ranks_told(&mut host), [vec![(30, 0), (31, 80)]]);
    // So does a skin made.
    skin_made(&host.book, 1);
    host.outgoing();
    assert_eq!(ranks_told(&mut host), [vec![(30, 0), (31, 80)]]);

    let seen = run(&mut host, "clear");
    assert_eq!(
        seen,
        [vec![json!("clear"), json!("ok"), Value::Null, json!(80)]]
    );
    assert_eq!(ranks_told(&mut host), [vec![(31, 80)]]);

    let seen = run(&mut host, "bad");
    assert!(
        seen[0][1..7].iter().all(|raised| *raised == json!(true)),
        "{seen:?}"
    );
    assert_eq!(seen[0][7], json!(false), "40 and 100 are in range");

    // They leave and join again: the account's ranks come back, and their game hears them.
    host.players(vec![]);
    host.outgoing();
    host.players(vec![player(1)]);
    host.outgoing();
    assert_eq!(ranks_told(&mut host), [vec![(31, 80), (40, 100)]]);
    assert_eq!(run(&mut host, "read"), [vec![json!("read"), json!(80)]]);
    assert_eq!(
        server.shared.attribute_ranks().load("acc1").unwrap(),
        vec![(31, 80), (40, 100)]
    );
}
