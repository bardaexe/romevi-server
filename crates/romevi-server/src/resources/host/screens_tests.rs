// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A used screen (`screen.used`) from the game's packet to the resources and the money.

use serde_json::json;

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen};
use crate::world::money::{Cause, Change, Proposal};
use romevi_session::packet::ToServer;

/// `source`'s game says that its player uses (`on`) or left the bank's screen beside them.
fn say(host: &mut Host, source: u64, on: bool) {
    let packet = ToServer::ScreenUsed {
        resource: "bank".into(),
        model: 0x1111_2222_3333_4444,
        position: [1.0, 0.0, 10.0],
        on,
    };
    host.push(source, &packet.encode().unwrap()).unwrap();
    host.outgoing();
}

/// A deposit `player`'s game made by itself.
fn transfer(player: u64) -> Proposal {
    Proposal {
        player,
        account: format!("acc{player}"),
        change: Change::Deposit(100),
        cause: Cause::Transfer,
        event: None,
        fill_up: None,
    }
}

/// A host with the resource `bank`, which has a page in the world and reports the visits.
fn bank(fixture: &Fixture) -> Host {
    fixture.resource(
        "bank",
        "scripts = ['server.lua']\ndui_pages = ['ui/bank.html']",
        "
        Player.OnModelScreenOpened(function(player, screen)
            seen('opened', player.Name, screen.model, player:GetModelScreen() ~= nil)
        end)
        Player.OnModelScreenClosed(function(player) seen('closed', player.Name) end)",
    );
    let ui = fixture.0.join("bank").join("ui");
    std::fs::create_dir_all(&ui).unwrap();
    std::fs::write(ui.join("bank.html"), "<html></html>").unwrap();
    let mut host = fixture.host(&["bank"]);
    host.players(vec![player(1), player(2)]);
    host
}

#[test]
fn only_the_visitor_s_own_transfers_are_refused_and_only_during_the_visit() {
    let fixture = Fixture::new();
    let mut host = bank(&fixture);
    assert!(!host.screen_refuses(&transfer(1)));
    say(&mut host, 1, true);
    say(&mut host, 1, true);
    assert_eq!(
        seen(&mut host),
        [vec![
            json!("opened"),
            json!("p1"),
            json!("0x1111222233334444"),
            json!(true)
        ]],
        "heard once, however often their game says it"
    );
    assert!(host.screen_refuses(&transfer(1)));
    assert!(!host.screen_refuses(&transfer(2)), "another player's");
    let spend = Proposal {
        cause: Cause::Spend,
        ..transfer(1)
    };
    assert!(!host.screen_refuses(&spend));
    say(&mut host, 1, false);
    assert!(!host.screen_refuses(&transfer(1)));
    assert_eq!(seen(&mut host), [vec![json!("closed"), json!("p1")]]);
}

#[test]
fn a_visit_whose_close_never_came_locks_nobody_out() {
    let fixture = Fixture::new();
    let mut host = bank(&fixture);
    // Teleported away; dead. Known to the money at once, before a frame.
    let mut away = player(1);
    away.coords = Some([500.0, 0.0, 10.0]);
    let mut dead = player(1);
    dead.dead = Some(true);
    for over in [away, dead] {
        say(&mut host, 1, true);
        assert!(host.screen_refuses(&transfer(1)));
        host.players(vec![over, player(2)]);
        assert!(!host.screen_refuses(&transfer(1)));
        host.players(vec![player(1), player(2)]);
    }
    // Their game connected again.
    host.connection(1, 10);
    say(&mut host, 1, true);
    host.connection(1, 11);
    assert!(!host.screen_refuses(&transfer(1)));
    // They left: the resources hear whose visit ended.
    say(&mut host, 1, true);
    host.outgoing();
    seen(&mut host);
    host.players(vec![player(2)]);
    host.outgoing();
    assert_eq!(seen(&mut host), [vec![json!("closed"), json!("p1")]]);
    // The resource stopped.
    say(&mut host, 2, true);
    assert!(host.screen_refuses(&transfer(2)));
    host.console("stop bank").unwrap();
    assert!(!host.screen_refuses(&transfer(2)));
}
