// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `CharacterSwitcher` through the resource host, with a fake game.

use super::{report, run, seen_named, sent, shop};
use crate::resources::host::Host;
use crate::resources::tests::Fixture;
use romevi_session::gameui::switcher::{Entry, Left, Options};
use romevi_session::packet::{ToClient, ToServer};
use serde_json::{Value, json};

const CHARACTERS: &str = "\
    Command.Register('add', function(player) \
        seen('add', player.CharacterSwitcher:Add({ id = 'maya', name = 'Maya', line = 'Police', \
            skin = { model = 0x1234, pieces = { 5, 6 } }, current = true })) \
        seen('add', player.CharacterSwitcher:Add({ id = 7, name = 'Leo' })) \
        seen('add', player.CharacterSwitcher:Add({ id = 7, name = 'Leo' })) end) \
    Command.Register('lock', function(player) \
        seen('lock', player.CharacterSwitcher:Change('maya', { locked = 'In prison', current = false })) end) \
    Command.Register('read', function(player) \
        local maya = player.CharacterSwitcher:Get('maya') \
        seen('read', maya.name, maya.line, maya.skin.pieces[2], maya.locked, maya.current, \
            #player.CharacterSwitcher:All(), player.CharacterSwitcher:GetCurrent()) end) \
    Command.Register('options', function(player) \
        local switcher = player.CharacterSwitcher \
        seen('options', switcher:SetOptions({ name = true, slots = 3 })) \
        seen('options', switcher:SetOptions({ counter = true, name = false })) \
        local now = switcher:GetOptions() \
        seen('options', now.name, now.line, now.counter, now.slots) \
        seen('options', switcher:SetOptions({ slots = false }), switcher:GetOptions().slots) \
        seen('options', switcher:Select(7)) \
        seen('options', switcher:Select('nobody')) \
        for _, wrong in ipairs({ { slots = 0 }, { slots = 1.5 }, { name = 'yes' }, { size = 1 } }) do \
            seen('options', (pcall(switcher.SetOptions, switcher, wrong))) end end) \
    Command.Register('open', function(player) seen('open', player.CharacterSwitcher:Open()) end) \
    Command.Register('wrong', function(player) \
        local switcher = player.CharacterSwitcher \
        for _, character in ipairs({ { name = 'No id' }, { id = 1 }, { id = 1, name = 'A', look = 1 } }) do \
            seen('wrong', select(2, pcall(switcher.Add, switcher, character))) end end) \
    CharacterSwitcher.OnChosen(function(player, id) seen('chosen', player.Id, id) end) \
    CharacterSwitcher.OnClosed(function(player, reason) seen('closed', player.Id, reason) end) ";

/// What the script said as `name` since the last call.
fn said(host: &mut Host, name: &str) -> Vec<Vec<Value>> {
    let heard = seen_named(host).into_iter();
    heard
        .filter_map(|(as_name, values)| (as_name == name).then_some(values))
        .collect()
}

fn entries(packets: &[ToClient]) -> Vec<Entry> {
    let last = packets.iter().rev().find_map(|packet| match packet {
        ToClient::UiSwitcher { entries, .. } => Some(entries.clone()),
        _ => None,
    });
    last.expect("the entries")
}

#[test]
fn characters_reach_the_game_and_a_choice_reaches_the_hook_with_the_script_s_id() {
    let fixture = Fixture::new();
    let mut host = shop(&fixture, CHARACTERS);
    report(&mut host, 1, ToServer::UiSwitcherSupport { shows: true });
    run(&mut host, "add");
    assert_eq!(
        said(&mut host, "add"),
        [
            vec![json!(true)],
            vec![json!(true)],
            vec![json!(false), json!("exists")]
        ]
    );
    let offered = entries(&sent(&mut host, 1));
    assert_eq!(offered.len(), 2);
    let maya = offered[0].look.as_ref().unwrap();
    assert_eq!((maya.model, maya.pieces.as_slice()), (0x1234, &[5, 6][..]));
    assert!(offered[0].current && !offered[1].current);

    run(&mut host, "open");
    assert_eq!(said(&mut host, "open"), [vec![json!(true)]]);
    assert_eq!(
        sent(&mut host, 1).last(),
        Some(&ToClient::UiSwitcherShow { open: true })
    );
    report(&mut host, 1, ToServer::UiSwitcherOpened);
    let closed = ToServer::UiSwitcherClosed {
        reason: Left::Chosen,
        key: Some(offered[1].key),
    };
    report(&mut host, 1, closed);
    assert_eq!(
        seen_named(&mut host),
        [
            ("closed".to_owned(), vec![json!(1), json!("chosen")]),
            ("chosen".to_owned(), vec![json!(1), json!(7)]),
        ]
    );
}

#[test]
fn a_script_says_what_it_shows_and_where_the_highlight_is() {
    let fixture = Fixture::new();
    let mut host = shop(&fixture, CHARACTERS);
    report(&mut host, 1, ToServer::UiSwitcherSupport { shows: true });
    run(&mut host, "add");
    let leo = entries(&sent(&mut host, 1))[1].key;
    run(&mut host, "options");
    let gone = json!([false, "gone"]);
    assert_eq!(
        json!(said(&mut host, "options")),
        json!([
            [true],
            [true],
            [false, false, true, 3],
            [true, null],
            [true],
            gone,
            [false],
            [false],
            [false],
            [false]
        ])
    );
    let packets = sent(&mut host, 1);
    let options = Options {
        counter: true,
        ..Options::default()
    };
    assert!(packets.contains(&ToClient::UiSwitcherOptions(options)));
    assert_eq!(
        packets.last(),
        Some(&ToClient::UiSwitcherSelect { key: leo })
    );
}

#[test]
fn a_change_keeps_what_it_does_not_name() {
    let fixture = Fixture::new();
    let mut host = shop(&fixture, CHARACTERS);
    report(&mut host, 1, ToServer::UiSwitcherSupport { shows: true });
    run(&mut host, "add");
    run(&mut host, "lock");
    assert_eq!(said(&mut host, "lock"), [vec![json!(true)]]);
    run(&mut host, "read");
    let read = said(&mut host, "read");
    let kept = [json!("Maya"), json!("Police"), json!(6), json!("In prison")];
    assert_eq!(read[0][..4], kept);
    assert_eq!(read[0][4..6], [json!(false), json!(2)]);
    let offered = entries(&sent(&mut host, 1));
    assert_eq!(offered[0].locked.as_deref(), Some("In prison"));
}

#[test]
fn mistakes_in_a_character_are_errors_that_say_what_was_expected() {
    let fixture = Fixture::new();
    let mut host = shop(&fixture, CHARACTERS);
    run(&mut host, "wrong");
    let said: Vec<String> = said(&mut host, "wrong")
        .iter()
        .map(|values| values[0].as_str().unwrap_or_default().to_owned())
        .collect();
    assert!(said[0].contains("needs an id"), "{said:?}");
    assert!(said[1].contains("name must be a string"), "{said:?}");
    assert!(said[2].contains("A character has no 'look'"), "{said:?}");
}
