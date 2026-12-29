// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players who sign in to the console from the game, as their games' packets come in: the right
//! password, guesses, an answer said again, one made up, one too long.
use super::*;
use crate::{
    app::money::game_tests::with_player,
    identity::attempts::{LOCKED_FOR, MOST_WRONG},
    resources::push_queue::PushReceiver,
};
use romevi_session::{console::MAX_PASSWORD, packet::ToServer};

const PASSWORD: &str = "seven lazy otters";

/// A server with the password, and a player whose game can open the field.
fn ready() -> (crate::Server, Requester, PushReceiver) {
    let (server, asking, pushed) = with_player(Some("acc1"));
    let password = RconPassword::new(PASSWORD, 1).unwrap();
    let _ = server.shared.operators.password.set(Arc::new(password));
    say(&server, &asking, &ToServer::ConsoleSupport { shows: true });
    (server, asking, pushed)
}

fn say(server: &crate::Server, asking: &Requester, packet: &ToServer) {
    let bytes = packet.encode().unwrap();
    server.shared.take_packets(asking, &bytes).unwrap();
}

fn answer(server: &crate::Server, asking: &Requester, ask: &str, password: &str) {
    let packet = ToServer::ConsoleSignIn {
        ask: ask.to_owned(),
        password: Typed::new(password.to_owned()),
    };
    say(server, asking, &packet);
}

/// The console's packets the game was sent since the last call.
fn told(pushed: &PushReceiver) -> Vec<ToClient> {
    let packets = pushed.try_iter().filter_map(|outgoing| match outgoing {
        Outgoing::Packets(bytes) => ToClient::decode(&bytes).ok(),
        _ => None,
    });
    packets
        .filter(|packet| {
            matches!(
                packet,
                ToClient::ConsoleAsk { .. } | ToClient::ConsoleTold { .. }
            )
        })
        .collect()
}

/// The token of the field just opened.
fn opened(pushed: &PushReceiver) -> (String, Option<u32>) {
    match told(pushed).as_slice() {
        [ToClient::ConsoleAsk { ask, left }] => (ask.clone(), *left),
        other => panic!("a field opens: {other:?}"),
    }
}

fn signed(server: &crate::Server, asking: &Requester) -> bool {
    let operators = &server.shared.operators;
    operators.signed(asking.id.get(), asking.connection, Instant::now())
}

fn asked(server: &crate::Server, asking: &Requester) -> Result<(), String> {
    server
        .shared
        .console_ask(asking.id.get(), asking.connection)
}

#[test]
fn a_player_with_the_password_is_the_console_until_they_leave() {
    let (server, asking, pushed) = ready();
    assert_eq!(asked(&server, &asking), Ok(()));
    let (ask, left) = opened(&pushed);
    assert_eq!(left, None);
    answer(&server, &asking, &ask, PASSWORD);
    let done = ToClient::ConsoleTold {
        result: SignIn::Done,
        seconds: 0,
    };
    assert_eq!(told(&pushed), [done]);
    assert!(signed(&server, &asking));
    // Back on another connection they are not, and neither is anybody else.
    let operators = &server.shared.operators;
    let (player, now) = (asking.id.get(), Instant::now());
    assert!(!operators.signed(player, asking.connection + 1, now));
    assert!(!operators.signed(player + 1, asking.connection, now));
    assert!(!operators.signed(player, asking.connection, now + SIGNED_IN_FOR));
    operators.left(player);
    assert!(!signed(&server, &asking));
}

#[test]
fn guessing_ends_after_a_few_wrong_ones() {
    let (server, asking, pushed) = ready();
    asked(&server, &asking).unwrap();
    let (mut ask, _) = opened(&pushed);
    for wanted in (1..MOST_WRONG).rev() {
        answer(&server, &asking, &ask, "otters lazy seven");
        let (next, left) = opened(&pushed);
        assert_eq!(left, Some(wanted));
        ask = next;
    }
    answer(&server, &asking, &ask, "otters lazy seven");
    let locked = ToClient::ConsoleTold {
        result: SignIn::Locked,
        seconds: LOCKED_FOR.as_secs(),
    };
    assert_eq!(told(&pushed), [locked]);
    // Not even the right one is looked at now, and no field opens.
    assert!(asked(&server, &asking).unwrap_err().contains("Too many"));
    assert!(!signed(&server, &asking));
}

#[test]
fn an_answer_counts_once_and_for_its_own_field_only() {
    let (server, asking, pushed) = ready();
    let late = || ToClient::ConsoleTold {
        result: SignIn::Late,
        seconds: 0,
    };
    // Nothing was asked.
    answer(&server, &asking, "made up", PASSWORD);
    assert_eq!(told(&pushed), [late()]);
    asked(&server, &asking).unwrap();
    let (first, _) = opened(&pushed);
    // The field that opened last is the one that counts.
    asked(&server, &asking).unwrap();
    let (second, _) = opened(&pushed);
    answer(&server, &asking, &first, PASSWORD);
    assert_eq!(told(&pushed), [late()]);
    answer(&server, &asking, &second, PASSWORD);
    assert!(signed(&server, &asking));
    // Said again after they signed out, it is worth nothing.
    assert!(server.shared.operators.sign_out(asking.id.get()));
    told(&pushed);
    answer(&server, &asking, &second, PASSWORD);
    assert_eq!(told(&pushed), [late()]);
    assert!(!signed(&server, &asking));
}

#[test]
fn an_answer_after_the_time_is_late() {
    let asking = Requester {
        id: PlayerId::new(1),
        connection: 7,
    };
    let now = Instant::now();
    let mut desk = Desk::default();
    let mut open = |until| {
        let ask = Ask {
            connection: 7,
            token: "t".into(),
            until,
        };
        desk.asks.insert(1, ask);
        desk.answered(&asking, "t", now)
    };
    assert!(open(now + Duration::from_secs(1)));
    assert!(!open(now));
}

#[test]
fn an_oversized_password_is_a_wrong_one() {
    let (server, asking, pushed) = ready();
    asked(&server, &asking).unwrap();
    let (ask, _) = opened(&pushed);
    answer(&server, &asking, &ask, &"x".repeat(MAX_PASSWORD + 1));
    assert_eq!(opened(&pushed).1, Some(MOST_WRONG - 1));
}

#[test]
fn no_field_opens_where_nobody_can_sign_in() {
    let (server, asking, pushed) = with_player(None);
    assert!(
        asked(&server, &asking)
            .unwrap_err()
            .contains("no RCON password")
    );
    let (server, asking, _pushed) = ready();
    let off = [(PLAYERS.to_owned(), "off".to_owned())];
    server.set_convars(off);
    assert!(asked(&server, &asking).unwrap_err().contains("nobody"));
    let (server, asking, _pushed) = ready();
    say(&server, &asking, &ToServer::ConsoleSupport { shows: false });
    assert!(asked(&server, &asking).unwrap_err().contains("update"));
    assert!(told(&pushed).is_empty());
}

#[test]
fn the_file_names_who_signed_in_and_never_the_password() {
    let folder = std::env::temp_dir().join(format!("romevi-operators-{}", token::issue()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("rcon_audit.log");
    let (server, asking, pushed) = ready();
    server.keep_console_audit(&file);
    asked(&server, &asking).unwrap();
    let (ask, _) = opened(&pushed);
    answer(&server, &asking, &ask, "a wrong password of mine");
    let (ask, _) = opened(&pushed);
    answer(&server, &asking, &ask, PASSWORD);
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(
        written.contains("p1 · #1 gave a wrong password in the game"),
        "{written}"
    );
    assert!(
        written.contains("p1 · #1 signed in from the game"),
        "{written}"
    );
    assert!(!written.contains("of mine") && !written.contains(PASSWORD));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_wait_is_said_in_minutes() {
    assert_eq!(again_in(Duration::from_secs(5)), "Try again in a minute.");
    assert_eq!(again_in(LOCKED_FOR), "Try again in 15 minutes.");
}
