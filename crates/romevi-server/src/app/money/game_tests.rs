// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players' games and the server's money: what a game is told, and what its own reports do.
use crate::resources::push_queue::{PushReceiver, channel};

use romevi_session::Order;
use romevi_session::PlayerId;
use romevi_session::order::Money;
use romevi_session::packet::{ToClient, ToServer};

use super::command;
use crate::app::{Hub, Requester};
use crate::resources::Outgoing;
use crate::world::money::{Balances, Cause};

/// A server without a world file and one player of `account` (none: signed in without one),
/// connected, with a push stream whose orders the receiver gets.
pub(in crate::app) fn with_player(
    account: Option<&str>,
) -> (crate::Server, Requester, PushReceiver) {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let (member, _) = server
        .shared
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    let asking = Requester {
        id: member.id,
        connection: member.connection,
    };
    drop(member);
    {
        let mut lobby = server.shared.lobby.lock().unwrap();
        let seat = lobby.seats.get_mut(&asking.id).unwrap();
        // Connected again on the same connection (its end left the seat).
        seat.left = None;
        seat.connection = asking.connection;
        seat.account = account.map(str::to_owned);
    }
    let (send, pushed) = channel();
    server
        .shared
        .streams
        .lock()
        .unwrap()
        .insert(asking.id, (asking.connection, send));
    (server, asking, pushed)
}

/// The balances each `money` order on the stream so far told the game.
fn told(pushed: &PushReceiver) -> Vec<(i64, i64)> {
    pushed
        .try_iter()
        .filter_map(|outgoing| match outgoing {
            Outgoing::Packets(bytes) => match ToClient::decode(&bytes).ok()? {
                ToClient::Order(Order::Money(Money { cash, bank })) => Some((cash, bank)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

pub(super) fn balances(shared: &Hub, account: &str) -> Balances {
    shared.money().balances(account).unwrap().unwrap()
}

#[test]
fn a_game_is_told_its_balances_when_it_listens_and_when_they_change() {
    let (server, asking, pushed) = with_player(Some("account:acc1"));
    let shared = &server.shared;
    shared
        .convars
        .write()
        .unwrap()
        .insert("money_start_bank".into(), "300".into());
    assert_eq!(
        shared.money_order(asking.id),
        Some(Order::Money(Money { cash: 0, bank: 300 }))
    );
    let id = asking.id.get().to_string();
    command(shared, &[&id, "cash", "add", "75"], "a test").unwrap();
    assert_eq!(told(&pushed), [(75, 300)]);
    // A change refused changes nothing, and tells nothing.
    assert!(command(shared, &[&id, "cash", "remove", "500"], "a test").is_err());
    assert!(told(&pushed).is_empty());
    assert_eq!(shared.money_order(PlayerId::new(99)), None);
}

#[test]
fn a_game_s_own_money_is_made_and_the_game_told_the_result() {
    let (server, asking, pushed) = with_player(Some("acc1"));
    let shared = &server.shared;
    // Without resources nobody asks: each change is made at once.
    shared.game_money(&asking, 120, 0);
    assert_eq!(balances(shared, "acc1"), Balances { cash: 120, bank: 0 });
    shared.game_money(&asking, -100, 100);
    assert_eq!(
        balances(shared, "acc1"),
        Balances {
            cash: 20,
            bank: 100
        }
    );
    shared.game_money(&asking, -20, 0);
    assert_eq!(told(&pushed), [(120, 0), (20, 100), (0, 100)]);
    let causes: Vec<_> = shared
        .money()
        .take_changed()
        .into_iter()
        .map(|changed| changed.cause)
        .collect();
    assert_eq!(
        causes,
        [Cause::Gain, Cause::Transfer, Cause::Transfer, Cause::Spend]
    );
}

#[test]
fn the_server_s_own_money_is_not_booked_again_when_a_game_reports_it() {
    let (server, asking, pushed) = with_player(Some("acc1"));
    let shared = &server.shared;
    let id = asking.id.get().to_string();
    command(shared, &[&id, "cash", "set", "5000"], "a test").unwrap();
    let has = |cash| assert_eq!(balances(shared, "acc1"), Balances { cash, bank: 0 });
    // An empty wallet: the game books the server's cash later, and an older mod reports it.
    shared.game_money(&asking, 5_000, 0);
    has(5_000);
    assert_eq!(told(&pushed), [(5_000, 0), (5_000, 0)]);
    // The same after each spawn and for a new body, which write it again.
    let again = |now| {
        shared.world(|world| world.seats.get_mut(&asking.id).unwrap().money.again(now));
    };
    for _ in 0..3 {
        again(std::time::Instant::now());
        shared.game_money(&asking, 5_000, 0);
        has(5_000);
    }
    let body = ToServer::LookMade {
        token: 1,
        made: true,
        missing: Vec::new(),
        heightless: false,
    };
    let _ = shared.take_packets(&asking, &body.encode().unwrap());
    shared.game_money(&asking, 5_000, 0);
    has(5_000);
    // Money the game really handed out counts, whatever was written just before.
    again(std::time::Instant::now());
    shared.game_money(&asking, 120, 0);
    has(5_120);
    shared.game_money(&asking, 120, 0);
    has(5_240);
}

#[test]
fn a_refused_change_is_put_back_in_the_game() {
    let (server, asking, pushed) = with_player(Some("acc1"));
    let shared = &server.shared;
    shared.game_money(&asking, 50, 0);
    assert_eq!(told(&pushed), [(50, 0)]);
    // More than the server has: refused, and the game told the server's balances again.
    shared.game_money(&asking, -80, 0);
    assert_eq!(told(&pushed), [(50, 0)]);
    // The game's gains with money_from_game off.
    shared
        .convars
        .write()
        .unwrap()
        .insert("money_from_game".into(), "off".into());
    shared.game_money(&asking, 1_000, 0);
    assert_eq!(told(&pushed), [(50, 0)]);
    assert_eq!(balances(shared, "acc1"), Balances { cash: 50, bank: 0 });
}

#[test]
fn without_the_server_s_money_a_game_is_told_nothing_until_it_is_on_again() {
    let (server, asking, pushed) = with_player(Some("acc1"));
    let shared = &server.shared;
    let set = |value: &str| {
        let mut convars = shared.convars.write().unwrap();
        convars.insert("money_enabled".into(), value.into());
    };
    shared.game_money(&asking, 50, 0);
    assert_eq!(told(&pushed), [(50, 0)]);
    set("off");
    shared.follow_money();
    shared.game_money(&asking, 30, 0);
    assert_eq!(shared.money_order(asking.id), None);
    assert!(told(&pushed).is_empty(), "nothing told, nothing given back");
    set("on");
    shared.follow_money();
    shared.follow_money();
    assert_eq!(told(&pushed), [(50, 0)], "told once");
    assert_eq!(balances(shared, "acc1"), Balances { cash: 50, bank: 0 });
}

#[test]
fn reports_from_a_player_without_an_account_or_an_old_connection_change_nothing() {
    let (server, asking, pushed) = with_player(None);
    server.shared.game_money(&asking, 500, 0);
    assert!(told(&pushed).is_empty());
    assert_eq!(server.shared.money_order(asking.id), None);
    let (server, asking, pushed) = with_player(Some("acc2"));
    let stale = Requester {
        id: asking.id,
        connection: asking.connection + 1,
    };
    server.shared.game_money(&stale, 500, 0);
    assert!(told(&pushed).is_empty());
    assert_eq!(server.shared.money().balances("acc2").unwrap(), None);
}
