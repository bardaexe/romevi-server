// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Player.OnConnecting` and `Arrival` as resources use them: a server's hub with its arrivals,
//! a host whose resource holds, lets in and refuses, and what each arrival's control stream is
//! told (`app::arrivals::Answer`).
use super::tests::{Fixture, grant, player, run, seen, tick, turn};
use crate::app::arrivals::Answer;
use crate::identity::arrivals::Newcomer;
use crate::resources::api::arrival;
use crate::resources::host::Host;
use romevi_session::{Error, Held, VERSION};
use serde_json::json;
use std::sync::{Arc, mpsc};

const SCRIPT: &str = r#"
local function find(id)
    for _, arrival in ipairs(Player.GetArrivals()) do
        if tostring(arrival):find('Arrival ' .. id .. ' ', 1, true) then return arrival end
    end
end

Player.OnConnecting(function(arrival)
    local name = arrival.Name
    if name == 'banned' then return arrival:Refuse('Banned: cheating') end
    if name == 'cancel' then return false end
    if name == 'free' then return end
    if name:find('^staff') then
        local bad = pcall(arrival.IsAllowed, arrival, '')
        return seen('staff', name, arrival:IsAdmin(), arrival:IsAllowed('queue.skip'), bad)
    end
    if name == 'late' then
        Thread.Wait(0)
        local ok, why = pcall(arrival.Hold, arrival, 'Too late')
        seen('late', ok, tostring(why):find('before it first waits', 1, true) ~= nil)
        return
    end
    local ok, why = arrival:Hold('Checking your account...')
    seen('hold', name, ok, why, arrival:IsWaiting(), #Player.GetArrivals(), tostring(arrival),
        arrival.Account, arrival:GetIdentifiers())
end)

Player.OnConnectingEnded(function(arrival, outcome)
    local player = arrival:GetPlayer()
    seen('ended', arrival.Name, outcome, player and player.Name or nil, arrival:IsWaiting())
end)

Player.OnJoining(function(player) seen('joining', player.Name) end)

Command.Register('allow', function(_, args)
    local ok, why = find(args[1]):Allow()
    seen('allow', ok, why)
end)

Command.Register('say', function(_, args)
    local arrival = find(args[1])
    local ok, why = arrival:SetMessage('Position 1 of 1', 0.5)
    local bad = pcall(arrival.SetMessage, arrival, '')
    local far = pcall(arrival.SetMessage, arrival, 'x', 2)
    seen('say', ok, why, bad, far)
end)
"#;

/// A server of `capacity` slots and a host whose resource runs [`SCRIPT`] on it.
fn world(capacity: usize) -> (crate::Server, Fixture, Host) {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity,
        key: String::new(),
    })
    .unwrap();
    let fixture = Fixture::new(SCRIPT);
    let host = fixture.host(Some(Arc::downgrade(&server.shared)));
    (server, fixture, host)
}

fn newcomer(name: &str, profile: Option<u64>) -> Newcomer {
    Newcomer {
        name: name.into(),
        account: profile.map(|profile| format!("acc{profile}")),
        profile,
        lease: None,
    }
}

/// `name` connects and the resources are asked: their number and their control stream.
fn arrive(
    server: &crate::Server,
    host: &mut Host,
    name: &str,
    profile: Option<u64>,
) -> (u64, mpsc::Receiver<Answer>) {
    let (id, answers) = server.shared.arrive(newcomer(name, profile)).unwrap();
    arrival::connecting(&mut host.runtime, &server.shared, id);
    turn(host);
    (id, answers)
}

fn held(message: &str) -> Held {
    Held {
        message: message.into(),
        progress: None,
    }
}

#[test]
fn a_refusal_ends_the_wait_with_its_text_and_is_heard() {
    let (server, _fixture, mut host) = world(4);
    let (_, answers) = arrive(&server, &mut host, "banned", None);
    assert!(
        matches!(answers.try_recv(), Ok(Answer::Refused(Error::Refused(text))) if text == "Banned: cheating")
    );
    let (_, cancelled) = arrive(&server, &mut host, "cancel", None);
    assert!(
        matches!(cancelled.try_recv(), Ok(Answer::Refused(Error::Refused(text))) if text.is_empty())
    );
    arrival::endings(&mut host.runtime, &server.shared);
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [
            vec![
                json!("ended"),
                json!("banned"),
                json!("refused"),
                json!(null),
                json!(false)
            ],
            vec![
                json!("ended"),
                json!("cancel"),
                json!("refused"),
                json!(null),
                json!(false)
            ],
        ]
    );
    assert_eq!(server.shared.connecting(), 0);
}

#[test]
fn nobody_holding_lets_them_in_at_once_unheard() {
    let (server, _fixture, mut host) = world(4);
    let (_, answers) = arrive(&server, &mut host, "free", None);
    assert!(matches!(answers.try_recv(), Ok(Answer::Seated(..))));
    arrival::endings(&mut host.runtime, &server.shared);
    turn(&mut host);
    assert!(seen(&mut host).is_empty());
}

#[test]
fn the_acl_lists_tell_staff_apart_while_they_connect() {
    let (server, _fixture, mut host) = world(4);
    grant(&host, "add_principal identifier.account:acc7 group.admin");
    grant(&host, "add_ace group.admin queue.skip allow");
    // Allowed by one identifier, denied by the other: the deny wins, as for a player.
    grant(&host, "add_ace identifier.romevi:8 queue.skip allow");
    grant(&host, "add_ace identifier.account:acc8 queue.skip deny");
    for (name, profile) in [("staff7", Some(7)), ("staff8", Some(8)), ("staff", None)] {
        arrive(&server, &mut host, name, profile);
    }
    let staff = |name: &str, admin: bool, allowed: bool| {
        vec![
            json!("staff"),
            json!(name),
            json!(admin),
            json!(allowed),
            json!(false),
        ]
    };
    assert_eq!(
        seen(&mut host),
        [
            staff("staff7", true, true),
            staff("staff8", false, false),
            staff("staff", false, false),
        ]
    );
}

#[test]
fn a_hold_shows_its_words_until_the_last_holder_allows() {
    let (server, _fixture, mut host) = world(4);
    let (id, answers) = arrive(&server, &mut host, "ana", Some(7));
    assert!(
        matches!(answers.try_recv(), Ok(Answer::Held(shown)) if shown == held("Checking your account..."))
    );
    assert_eq!(
        seen(&mut host),
        [vec![
            json!("hold"),
            json!("ana"),
            json!(true),
            json!(null),
            json!(true),
            json!(1),
            json!(format!("Arrival {id} (ana)")),
            json!("account:acc7"),
            json!(["account:acc7", "romevi:7"]),
        ]]
    );
    // The same account cannot join beside them, held or seated.
    assert!(matches!(
        server.shared.arrive(newcomer("ana2", Some(7))),
        Err(Error::Ticket)
    ));
    run(&mut host, &format!("say {id}"));
    assert_eq!(
        seen(&mut host),
        [vec![
            json!("say"),
            json!(true),
            json!(null),
            json!(false),
            json!(false)
        ]]
    );
    run(&mut host, &format!("allow {id}"));
    let Ok(Answer::Seated(seated, ..)) = answers.try_recv().map(|answer| match answer {
        Answer::Held(_) => answers.try_recv().unwrap(),
        other => other,
    }) else {
        panic!("seated");
    };
    assert_eq!(
        seen(&mut host),
        [vec![json!("allow"), json!(true), json!(null)]]
    );
    // Heard as the resources learn of the player: just before their join.
    arrival::endings(&mut host.runtime, &server.shared);
    turn(&mut host);
    assert!(seen(&mut host).is_empty());
    let mut listed = player(seated.get());
    listed.name = "ana".into();
    host.players(vec![listed]);
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [
            vec![
                json!("ended"),
                json!("ana"),
                json!("joined"),
                json!("ana"),
                json!(false)
            ],
            vec![json!("joining"), json!("ana")],
        ]
    );
}

#[test]
fn allow_on_a_full_server_keeps_the_hold_until_a_seat_frees() {
    let (server, _fixture, mut host) = world(1);
    let (bob, _) = server
        .shared
        .join(&format!("JOIN {VERSION} guest bob -"))
        .unwrap();
    let bob = bob.id;
    let (id, answers) = arrive(&server, &mut host, "ana", None);
    seen(&mut host);
    run(&mut host, &format!("allow {id}"));
    assert_eq!(
        seen(&mut host),
        [vec![json!("allow"), json!(false), json!("full")]]
    );
    assert!(server.shared.arrival_waiting(id));
    server.shared.world(|lobby| lobby.remove(bob));
    run(&mut host, &format!("allow {id}"));
    assert_eq!(
        seen(&mut host),
        [vec![json!("allow"), json!(true), json!(null)]]
    );
    assert!(
        answers
            .iter()
            .any(|answer| matches!(answer, Answer::Seated(..)))
    );
}

#[test]
fn a_game_that_left_ends_the_wait_and_a_hold_after_a_wait_raises() {
    let (server, _fixture, mut host) = world(4);
    let (id, _answers) = arrive(&server, &mut host, "ana", None);
    server.shared.arrival_left(id);
    arrival::endings(&mut host.runtime, &server.shared);
    turn(&mut host);
    let heard = seen(&mut host);
    assert_eq!(
        heard[1],
        [
            json!("ended"),
            json!("ana"),
            json!("left"),
            json!(null),
            json!(false)
        ]
    );
    // A handler that waits before it holds has let them in; holding then is a mistake.
    let (_, answers) = arrive(&server, &mut host, "late", None);
    assert!(matches!(answers.try_recv(), Ok(Answer::Seated(..))));
    tick(&mut host, 10);
    assert_eq!(
        seen(&mut host),
        [vec![json!("late"), json!(false), json!(true)]]
    );
}

#[test]
fn holding_off_or_at_the_cap_answers_full_and_a_stopped_resource_lets_go() {
    let (server, _fixture, mut host) = world(4);
    server
        .shared
        .convars
        .write()
        .unwrap()
        .insert("sv_connecting_max".into(), "0".into());
    let (_, answers) = arrive(&server, &mut host, "ana", None);
    let heard = seen(&mut host);
    assert_eq!(
        (&heard[0][2], &heard[0][3]),
        (&json!(false), &json!("full"))
    );
    // Nobody holds: decided by refusals alone, and let in.
    assert!(matches!(answers.try_recv(), Ok(Answer::Seated(..))));
    server.shared.convars.write().unwrap().clear();
    let (_, answers) = arrive(&server, &mut host, "bo", None);
    assert!(matches!(answers.try_recv(), Ok(Answer::Held(_))));
    server.shared.arrivals_stopped("mode");
    assert!(matches!(answers.try_recv(), Ok(Answer::Seated(..))));
}
