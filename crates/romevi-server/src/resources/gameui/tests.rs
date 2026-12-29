// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Interaction`, `Menu`, `Dialog` and the notices through the resource host, with a fake game:
//! what a script asks reaches the player's packets, and what the game reports reaches the hooks
//! only when the server agrees (`crate::world::gameui`).

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen_named};
use romevi_session::gameui::{Closed, Target};
use romevi_session::packet::{ToClient, ToServer};
use serde_json::json;
use std::time::{Duration, Instant};

mod options;
mod pause;
mod switcher;

/// A host running `server` as resource `shop`, with player 1 joined and spawned.
fn shop(fixture: &Fixture, server: &str) -> Host {
    fixture.resource("shop", "scripts = ['server.lua']", server);
    let mut host = fixture.host(&["shop"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host.players(vec![player(1)]);
    crate::resources::api::player::spawned(&host.book, 1);
    host.ui_refresh();
    host.outgoing();
    host
}

/// Player 1 runs a command; what it printed is heard.
fn run(host: &mut Host, line: &str) {
    host.player_command(1, &format!("/{line}"));
    host.outgoing();
    host.outgoing();
}

/// What player `id`'s game was sent since the last call.
fn sent(host: &mut Host, id: u64) -> Vec<ToClient> {
    host.outgoing();
    let mut packets = Vec::new();
    loop {
        let bytes = host.pull(id);
        if bytes.is_empty() {
            return packets;
        }
        packets.extend(
            romevi_session::packet::lines(&bytes)
                .map(|line| ToClient::decode(line).expect("a packet the game understands")),
        );
    }
}

fn report(host: &mut Host, id: u64, packet: ToServer) {
    host.push(id, &packet.encode().unwrap()).unwrap();
    host.outgoing();
}

#[test]
fn an_interaction_reaches_the_game_and_a_use_reaches_the_hook_once() {
    let fixture = Fixture::new();
    let mut host = shop(
        &fixture,
        "local counter = Interaction.Create(Vector3(1.0, 0.0, 10.0), { label = 'Buy a coffee', hold = 600 }) \
         Interaction.OnUsed(function(interaction, player, at) seen('used', interaction == counter, player.Id, at.x) end) \
         seen('made', counter.Id, #Interaction.All(), Interaction.Get(counter.Id) == counter)",
    );
    let made = seen_named(&mut host);
    assert_eq!(made[0].0, "made");
    let id = made[0].1[0].as_u64().unwrap() as u32;
    assert_eq!(made[0].1[1..], [json!(1), json!(true)]);
    let now = Instant::now();
    host.ui_maintain(now);
    let packets = sent(&mut host, 1);
    let Some(ToClient::UiInteractions { set, remove, .. }) = packets.first() else {
        panic!("no interactions were sent: {packets:?}");
    };
    assert_eq!(set.len(), 1);
    assert_eq!(set[0].id, id);
    assert_eq!(set[0].label, "Buy a coffee");
    assert_eq!(set[0].hold, 600);
    assert!(remove.is_empty());
    report(
        &mut host,
        1,
        ToServer::UiUsed {
            id,
            at: None,
            option: None,
        },
    );
    // Again at once: within the hold, it does not count.
    report(
        &mut host,
        1,
        ToServer::UiUsed {
            id,
            at: None,
            option: None,
        },
    );
    // An id it does not have.
    report(
        &mut host,
        1,
        ToServer::UiUsed {
            id: id + 99,
            at: None,
            option: None,
        },
    );
    assert_eq!(
        seen_named(&mut host),
        [("used".to_owned(), vec![json!(true), json!(1), json!(1.0)])]
    );
    host.stop_all();
}

#[test]
fn an_interaction_is_not_used_from_too_far_and_goes_with_its_resource() {
    let fixture = Fixture::new();
    let mut host = shop(
        &fixture,
        "Interaction.Create(Vector3(30.0, 0.0, 10.0), { label = 'Far' }) \
         Interaction.OnUsed(function() seen('used') end)",
    );
    host.ui_maintain(Instant::now());
    let packets = sent(&mut host, 1);
    let Some(ToClient::UiInteractions { set, .. }) = packets.first() else {
        panic!("no interactions were sent");
    };
    let id = set[0].id;
    report(
        &mut host,
        1,
        ToServer::UiUsed {
            id,
            at: None,
            option: None,
        },
    );
    assert!(seen_named(&mut host).is_empty());
    host.console("stop shop").unwrap();
    host.ui_maintain(Instant::now() + Duration::from_secs(1));
    let packets = sent(&mut host, 1);
    assert!(
        packets
            .iter()
            .any(|p| matches!(p, ToClient::UiInteractions { remove, .. } if remove == &vec![id])),
        "{packets:?}"
    );
}

#[test]
fn a_prompt_on_a_model_has_its_place_from_the_game_and_words_of_a_player_s_own() {
    let fixture = Fixture::new();
    let mut host = shop(
        &fixture,
        "local till = Interaction.CreateOnModel(-5, { label = 'Rob', offset = Vector3(0.0, 0.5, 1.0) }) \
         seen('made', till:GetTarget(), till:GetPosition()) \
         Interaction.OnUsed(function(interaction, player, at) \
             seen('used', at.x, interaction:SetLabelFor(player, 'Empty')) end)",
    );
    assert_eq!(seen_named(&mut host)[0].1[0], json!(-5));
    let now = Instant::now();
    host.ui_maintain(now);
    let packets = sent(&mut host, 1);
    let Some(ToClient::UiInteractions { set, .. }) = packets.first() else {
        panic!("no interactions were sent: {packets:?}");
    };
    let (id, offset) = (set[0].id, [0.0, 0.5, 1.0]);
    let model = (-5i64) as u64;
    assert_eq!(set[0].target, Target::Model { model, offset });
    // Without a place, and from one the player is not at: not counted.
    report(
        &mut host,
        1,
        ToServer::UiUsed {
            id,
            at: None,
            option: None,
        },
    );
    let at = |x| ToServer::UiUsed {
        id,
        at: Some([x, 0.0, 10.0]),
        option: None,
    };
    report(&mut host, 1, at(50.0));
    report(&mut host, 1, at(1.0));
    assert_eq!(
        seen_named(&mut host),
        [("used".to_owned(), vec![json!(1.0), json!(true)])]
    );
    host.ui_maintain(now + Duration::from_secs(1));
    let packets = sent(&mut host, 1);
    assert!(
        matches!(packets.first(), Some(ToClient::UiInteractions { set, .. }) if set[0].label == "Empty"),
        "{packets:?}"
    );
}

const COFFEE: &str = "local menu = Menu.Create({ title = 'Coffee', items = { \
    { id = 'espresso', label = 'Espresso', price = 4, data = { secret = 1 } }, \
    { id = 'beans', label = 'Beans', category = 'Take home', disabled = true }, \
    { id = 'latte', label = 'Latte', price = 6 } } }) \
    Command.Register('coffee', function(player) seen('open', menu:Open(player, { perPlayer = { latte = { price = 5 } } })) end) \
    Command.Register('shopstyle', function(player) seen('shop', Menu.Create({ style = 'shop', items = { { id = 1, label = 'A' } } }):Open(player)) end) \
    Command.Register('close', function(player) seen('close', menu:Close(player)) end) \
    Menu.OnSelected(function(m, player, selection) seen('selected', m == menu, player.Id, selection.item.id, selection.item.price, (selection.item.data or {}).secret, selection.index) end) \
    Menu.OnHighlighted(function(m, player, selection) seen('highlighted', selection.item.id) end) \
    Menu.OnClosed(function(m, player, reason) seen('closed', m == menu, reason) end) ";

fn opened(host: &mut Host) -> romevi_session::gameui::Menu {
    let packets = sent(host, 1);
    packets
        .into_iter()
        .find_map(|packet| match packet {
            ToClient::UiMenu(menu) => Some(menu),
            _ => None,
        })
        .expect("a menu was sent")
}

#[test]
fn a_menu_sends_rows_without_data_and_hears_only_real_choices() {
    let fixture = Fixture::new();
    let mut host = shop(&fixture, COFFEE);
    run(&mut host, "coffee");
    assert_eq!(
        seen_named(&mut host),
        [("open".to_owned(), vec![json!(true)])]
    );
    let menu = opened(&mut host);
    assert_eq!(menu.title, "Coffee");
    assert_eq!(menu.rows.len(), 3);
    assert_eq!(menu.rows[0].price, "$4");
    // This player's own price.
    assert_eq!(menu.rows[2].price, "$5");
    assert!(menu.rows[1].disabled);
    assert_eq!(menu.rows[1].category, "Take home");
    let wire = serde_json::to_string(&ToClient::UiMenu(menu.clone())).unwrap();
    assert!(
        !wire.contains("secret") && !wire.contains("espresso"),
        "{wire}"
    );
    let serial = menu.serial;
    report(&mut host, 1, ToServer::UiMenuSelected { serial, row: 2 });
    report(&mut host, 1, ToServer::UiMenuSelected { serial, row: 1 });
    report(&mut host, 1, ToServer::UiMenuSelected { serial, row: 7 });
    report(
        &mut host,
        1,
        ToServer::UiMenuSelected {
            serial: serial + 1,
            row: 0,
        },
    );
    report(&mut host, 1, ToServer::UiMenuSelected { serial, row: 0 });
    report(&mut host, 1, ToServer::UiMenuHighlighted { serial, row: 2 });
    assert_eq!(
        seen_named(&mut host),
        [
            (
                "selected".to_owned(),
                vec![
                    json!(true),
                    json!(1),
                    json!("latte"),
                    json!(5),
                    json!(null),
                    json!(3)
                ]
            ),
            (
                "selected".to_owned(),
                vec![
                    json!(true),
                    json!(1),
                    json!("espresso"),
                    json!(4),
                    json!(1),
                    json!(1)
                ]
            ),
            ("highlighted".to_owned(), vec![json!("latte")]),
        ]
    );
    // The player pressed back.
    report(
        &mut host,
        1,
        ToServer::UiMenuClosed {
            serial,
            reason: Closed::Back,
        },
    );
    assert_eq!(
        seen_named(&mut host),
        [("closed".to_owned(), vec![json!(true), json!("back")])]
    );
    // The shop style is not available yet.
    run(&mut host, "shopstyle");
    assert_eq!(
        seen_named(&mut host),
        [("shop".to_owned(), vec![json!(false), json!("unsupported")])]
    );
    host.stop_all();
}

#[test]
fn a_menu_closes_for_a_script_and_when_the_player_leaves() {
    let fixture = Fixture::new();
    let mut host = shop(&fixture, COFFEE);
    run(&mut host, "coffee");
    let serial = opened(&mut host).serial;
    run(&mut host, "close");
    let packets = sent(&mut host, 1);
    assert!(
        packets.contains(&ToClient::UiMenuClose { serial }),
        "{packets:?}"
    );
    run(&mut host, "coffee");
    sent(&mut host, 1);
    host.players(vec![]);
    host.outgoing();
    let heard: Vec<_> = seen_named(&mut host)
        .into_iter()
        .filter(|(name, _)| name == "closed")
        .collect();
    assert_eq!(
        heard,
        [
            ("closed".to_owned(), vec![json!(true), json!("script")]),
            ("closed".to_owned(), vec![json!(true), json!("left")]),
        ]
    );
    host.stop_all();
}

#[test]
fn a_menu_is_refused_to_a_player_not_spawned_or_whose_game_cannot_show_it() {
    let fixture = Fixture::new();
    let mut host = shop(&fixture, COFFEE);
    crate::resources::api::player::out_of_world(&host.book, 1, false);
    host.ui_refresh();
    run(&mut host, "coffee");
    assert_eq!(
        seen_named(&mut host),
        [("open".to_owned(), vec![json!(false), json!("not-spawned")])]
    );
    crate::resources::api::player::spawned(&host.book, 1);
    host.ui_refresh();
    report(
        &mut host,
        1,
        ToServer::UiSupport(romevi_session::gameui::Support {
            menu: false,
            ..romevi_session::gameui::Support::ALL
        }),
    );
    host.ui_maintain(Instant::now() + Duration::from_secs(1));
    run(&mut host, "coffee");
    assert_eq!(
        seen_named(&mut host),
        [("open".to_owned(), vec![json!(false), json!("unsupported")])]
    );
    host.stop_all();
}

#[test]
fn a_dialog_resolves_with_the_choice_and_ends_quietly_when_the_player_leaves() {
    let fixture = Fixture::new();
    let mut host = shop(
        &fixture,
        "Command.Register('ask', function(player) \
             local asked = Dialog.Ask(player, { title = 'Garage', text = 'Sell it?', choices = { 'Yes', 'No', 'Maybe' } }) \
             seen('answer', asked:Await()) \
         end) \
         Command.Register('wait', function(player) \
             local asked = Dialog.Ask(player, { text = 'Still there?' }) \
             asked:Await() \
             seen('never') \
         end)",
    );
    run(&mut host, "ask");
    let packets = sent(&mut host, 1);
    let Some(ToClient::UiDialog { id, choices, .. }) = packets.first().cloned() else {
        panic!("no dialog was sent: {packets:?}");
    };
    assert_eq!(choices, ["Yes", "No", "Maybe"]);
    // A choice it did not have, then a real one.
    report(
        &mut host,
        1,
        ToServer::UiDialogAnswer {
            id,
            choice: Some(4),
        },
    );
    report(
        &mut host,
        1,
        ToServer::UiDialogAnswer {
            id,
            choice: Some(3),
        },
    );
    host.runtime
        .tick(Duration::from_secs(1), Duration::from_millis(5));
    host.outgoing();
    assert_eq!(
        seen_named(&mut host),
        [("answer".to_owned(), vec![json!(3)])]
    );
    run(&mut host, "wait");
    sent(&mut host, 1);
    host.players(vec![]);
    host.runtime
        .tick(Duration::from_secs(2), Duration::from_millis(5));
    host.outgoing();
    assert!(seen_named(&mut host).is_empty());
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host.stop_all();
}

#[test]
fn notices_reach_the_game_within_their_rate() {
    let fixture = Fixture::new();
    let mut host = shop(
        &fixture,
        "Command.Register('hello', function(player) \
             seen('first', player:Notify('Hello', { kind = 'card', title = 'Garage', duration = 4000 })) \
             for i = 1, 12 do player:Notify('again') end \
             seen('over', player:Notify('one too many')) \
             seen('objective', player:SetObjective('Find the car')) \
             seen('clear', player:ClearNotices('card')) \
         end) \
         Command.Register('bad', function(player) \
             local ok, err = pcall(function() player:Notify('x', { kind = 'popup' }) end) \
             seen('bad', ok, tostring(err):find(\"must be 'toast'\", 1, true) ~= nil) \
         end) \
         Command.Register('long', function(player) \
             seen('fits', player:Notify(('ש'):rep(200))) \
             seen('over', (pcall(function() player:Notify(('ש'):rep(201)) end))) \
         end)",
    );
    run(&mut host, "hello");
    assert_eq!(
        seen_named(&mut host),
        [
            ("first".to_owned(), vec![json!(true)]),
            ("over".to_owned(), vec![json!(false), json!("limit")]),
            ("objective".to_owned(), vec![json!(true)]),
            ("clear".to_owned(), vec![json!(true)]),
        ]
    );
    let packets = sent(&mut host, 1);
    assert_eq!(
        packets.first(),
        Some(&ToClient::UiNotice {
            kind: "card".into(),
            title: "Garage".into(),
            text: "Hello".into(),
            ms: Some(4000),
        })
    );
    let notices = packets
        .iter()
        .filter(|p| matches!(p, ToClient::UiNotice { .. }))
        .count();
    assert_eq!(notices, crate::world::gameui::NOTICES_PER_SECOND);
    assert!(packets.contains(&ToClient::UiObjective {
        text: Some("Find the car".into())
    }));
    assert!(packets.contains(&ToClient::UiNoticeClear {
        kind: Some("card".into())
    }));
    run(&mut host, "bad");
    assert_eq!(
        seen_named(&mut host),
        [("bad".to_owned(), vec![json!(false), json!(true)])]
    );
    run(&mut host, "long");
    assert_eq!(
        seen_named(&mut host),
        [
            // The ten of this second are used up; the text itself was taken.
            ("fits".to_owned(), vec![json!(false), json!("limit")]),
            ("over".to_owned(), vec![json!(false)]),
        ]
    );
    host.stop_all();
}
