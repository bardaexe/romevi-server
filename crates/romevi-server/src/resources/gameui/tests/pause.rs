// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `PausePage`, `PauseEntry` and `PauseMenu` through the resource host, with a fake game.

use super::{report, run, seen_named, sent, shop};
use crate::resources::host::Host;
use crate::resources::tests::Fixture;
use romevi_session::gameui::{Closed, Support, pause};
use romevi_session::packet::{ToClient, ToServer};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const GARAGE: &str = "local more = PausePage.Create({ title = 'More', sections = { { rows = { \
        { id = 'text', kind = 'text', label = 'Nothing' } } } } }) \
    local page = PausePage.Create({ title = 'Garage', sections = { { id = 'car', title = 'My car', rows = { \
        { id = 'bring', kind = 'action', label = 'Bring my car', data = { price = 50 } }, \
        { id = 'lock', kind = 'toggle', label = 'Lock', value = true }, \
        { id = 'colour', kind = 'choice', label = 'Colour', choices = { 'Red', 'Blue' } }, \
        { id = 'more', kind = 'page', label = 'More', page = more }, \
        { id = 'closed', kind = 'action', label = 'Closed', disabled = true } } } } }) \
    local entry = PauseEntry.Create({ label = 'Garage', pages = { page } }) \
    PausePage.OnSelected(function(shown, player, selection) \
        seen('selected', shown == page, player.Id, selection.row.id, selection.row.data.price, selection.index) end) \
    PausePage.OnChanged(function(shown, player, change) \
        seen('changed', change.row.id, change.value, change.previous, change.row.value) end) \
    PausePage.OnOpened(function(shown, player) seen('opened', shown:GetTitle()) end) \
    PausePage.OnClosed(function(shown, player, reason) seen('closed', shown.Id, reason) end) \
    Command.Register('place', function(player) seen('place', entry:GetPlacement(player)) end) \
    Command.Register('open', function(player) seen('open', page:Open(player)) end) \
    Command.Register('rename', function(player) page:SetRow('bring', { label = 'Fetch it' }) end) \
    Command.Register('mine', function(player) page:SetRowFor(player, 'bring', { label = 'For you' }) end) \
    Command.Register('value', function(player) seen('value', page:GetValue('lock', player), page:GetValue('colour', player)) end) \
    Command.Register('delete', function(player) seen('delete', page:Delete(), page:Delete()) end) \
    Command.Register('add', function(player) \
        page:AddRow('car', { id = 'new', kind = 'slider', label = 'New' }, 1) \
        page:MoveRow('new', 2) \
        page:RemoveRow('lock') \
        local ids = {} \
        for _, row in ipairs(page:GetSections()[1].rows) do ids[#ids + 1] = row.id end \
        seen('rows', table.concat(ids, ' ')) end) ";

fn supports(host: &mut Host, pause: pause::Support) {
    let support = Support {
        pause,
        ..Support::ALL
    };
    report(host, 1, ToServer::UiSupport(support));
}

/// The garage, on a game that can show pages: what the game was sent of the page and the entries.
fn garage(fixture: &Fixture, now: Instant) -> (Host, pause::Page, Vec<pause::Entry>) {
    let mut host = shop(fixture, GARAGE);
    supports(
        &mut host,
        pause::Support {
            pages: true,
            ..pause::Support::default()
        },
    );
    host.ui_maintain(now);
    let packets = sent(&mut host, 1);
    let [
        ToClient::UiPausePage(page),
        ToClient::UiPauseEntries { entries, .. },
    ] = &packets[..]
    else {
        panic!("{packets:?}");
    };
    let (page, entries) = (page.clone(), entries.clone());
    (host, page, entries)
}

fn pages(host: &mut Host) -> Vec<pause::Page> {
    sent(host, 1)
        .into_iter()
        .filter_map(|packet| match packet {
            ToClient::UiPausePage(page) => Some(page),
            _ => None,
        })
        .collect()
}

/// A press on row `row` of `page` as it was sent.
fn press(page: &pause::Page, row: u32) -> ToServer {
    ToServer::UiPauseSelected {
        page: page.page,
        serial: page.serial,
        row,
    }
}

fn opened(page: &pause::Page) -> ToServer {
    ToServer::UiPauseOpened {
        page: page.page,
        serial: page.serial,
    }
}

fn heard(name: &str, values: Vec<Value>) -> (String, Vec<Value>) {
    (name.to_owned(), values)
}

#[test]
fn a_page_reaches_the_game_without_ids_or_data_and_only_real_presses_are_heard() {
    let fixture = Fixture::new();
    let (mut host, page, entries) = garage(&fixture, Instant::now());
    assert_eq!(entries[0].pages, [page.page]);
    let text = serde_json::to_string(&page).unwrap();
    assert!(!text.contains("bring") && !text.contains("price"), "{text}");
    assert_eq!(page.sections[0].rows[1].value, 1);
    report(&mut host, 1, press(&page, 0));
    let another_version = pause::Page {
        serial: page.serial + 9,
        ..page.clone()
    };
    report(&mut host, 1, press(&another_version, 0));
    report(&mut host, 1, press(&page, 4)); // greyed
    let switched = ToServer::UiPauseChanged {
        page: page.page,
        serial: page.serial,
        row: 1,
        value: 0,
    };
    report(&mut host, 1, switched);
    report(&mut host, 1, press(&page, 2));
    assert_eq!(
        seen_named(&mut host),
        [
            heard(
                "selected",
                vec![json!(true), json!(1), json!("bring"), json!(50), json!(1)]
            ),
            heard(
                "changed",
                vec![json!("lock"), json!(false), json!(true), json!(false)]
            ),
            heard(
                "changed",
                vec![json!("colour"), json!(2), json!(1), json!(2)]
            ),
        ]
    );
    run(&mut host, "value");
    assert_eq!(
        seen_named(&mut host),
        [heard("value", vec![json!(false), json!(2)])]
    );
    host.stop_all();
}

#[test]
fn a_page_row_a_change_and_a_row_of_one_player_send_new_versions() {
    let fixture = Fixture::new();
    let now = Instant::now();
    let (mut host, page, _) = garage(&fixture, now);
    report(&mut host, 1, opened(&page));
    report(&mut host, 1, press(&page, 3));
    let more = pages(&mut host).remove(0);
    assert_eq!((more.title.as_str(), more.tab), ("More", Some(page.page)));
    run(&mut host, "rename");
    run(&mut host, "mine");
    host.ui_maintain(now + Duration::from_secs(1));
    let changed = pages(&mut host).remove(0);
    assert_eq!(changed.sections[0].rows[0].label, "For you");
    assert!(changed.serial > page.serial);
    seen_named(&mut host);
    run(&mut host, "add");
    assert_eq!(
        seen_named(&mut host),
        [heard("rows", vec![json!("bring new colour more closed")])]
    );
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host.stop_all();
}

#[test]
fn a_game_says_where_an_entry_is_and_what_it_cannot_do() {
    let fixture = Fixture::new();
    let mut host = shop(&fixture, GARAGE);
    run(&mut host, "open");
    supports(
        &mut host,
        pause::Support {
            pages: true,
            entries: true,
            ..pause::Support::default()
        },
    );
    run(&mut host, "open");
    run(&mut host, "place");
    let answers = seen_named(&mut host);
    let refused = heard("open", vec![json!(false), json!("unsupported")]);
    assert_eq!(answers[..2], [refused.clone(), refused]);
    assert_eq!(answers[2].1[0], json!("list"));
    host.stop_all();
}

#[test]
fn a_page_opened_closed_and_deleted_is_heard_each_time() {
    let fixture = Fixture::new();
    let (mut host, page, _) = garage(&fixture, Instant::now());
    let id = page.page;
    report(&mut host, 1, opened(&page));
    let back = ToServer::UiPauseClosed {
        page: id,
        reason: Closed::Back,
    };
    report(&mut host, 1, back);
    report(&mut host, 1, opened(&page));
    run(&mut host, "delete");
    assert_eq!(
        seen_named(&mut host),
        [
            heard("opened", vec![json!("Garage")]),
            heard("closed", vec![json!(id), json!("back")]),
            heard("opened", vec![json!("Garage")]),
            heard("delete", vec![json!(true), json!(false)]),
            heard("closed", vec![json!(id), json!("deleted")]),
        ]
    );
    assert!(sent(&mut host, 1).contains(&ToClient::UiPauseForget { page: id }));
    host.stop_all();
}

/// `PausePage.Create` with one section of these rows.
fn with_rows(rows: &str) -> String {
    format!("PausePage.Create({{ title = 'A', sections = {{ {{ rows = {{ {rows} }} }} }} }})")
}

#[test]
fn mistakes_in_a_page_are_errors_that_say_what_was_expected() {
    let wrong = [
        (
            "PausePage.Create({ title = 'A', sections = {} })".to_owned(),
            "1 to 8 sections",
        ),
        (
            with_rows("{ id = 'a', kind = 'input', label = 'A' }"),
            "kind must be",
        ),
        (
            with_rows("{ id = 'a', kind = 'choice', label = 'A', choices = { 'One' } }"),
            "2 to 16 texts",
        ),
        (
            with_rows("{ id = 'a', kind = 'slider', label = 'A', value = 11 }"),
            "0 to 10",
        ),
        (
            with_rows("{ id = 'a', kind = 'page', label = 'A' }"),
            "must be a PausePage",
        ),
        (
            with_rows(
                "{ id = 'a', kind = 'text', label = 'A' }, { id = 'a', kind = 'text', label = 'B' }",
            ),
            "two rows have the id a",
        ),
        (
            "PauseEntry.Create({ label = 'A', pages = {} })".to_owned(),
            "1 to 6 pages",
        ),
    ];
    for (script, expected) in wrong {
        let fixture = Fixture::new();
        let checked =
            format!("local ok, why = pcall(function() {script} end) seen('why', ok, why)");
        let mut host = shop(&fixture, &checked);
        let why = json!(seen_named(&mut host)).to_string();
        assert!(why.contains(expected), "{script}: {why}");
        host.stop_all();
    }
}

#[test]
fn the_entries_of_the_game_are_changed_only_where_they_may_be() {
    let fixture = Fixture::new();
    let mut host = shop(
        &fixture,
        "seen('names', PauseMenu.GetGameEntries()[1]) \
         seen('settings', PauseMenu.SetGameEntry('settings', { hidden = true })) \
         seen('casino', PauseMenu.SetGameEntry('casino', { hidden = true })) \
         PauseMenu.SetGameEntry('store', { label = 'Shop' }) \
         seen('store', PauseMenu.GetGameEntry('store').label)",
    );
    assert_eq!(
        seen_named(&mut host),
        [
            heard("names", vec![json!("store")]),
            heard("settings", vec![json!(false), json!("protected")]),
            heard("casino", vec![json!(false), json!("unknown")]),
            heard("store", vec![json!("Shop")]),
        ]
    );
    supports(
        &mut host,
        pause::Support {
            game_entries: true,
            ..pause::Support::default()
        },
    );
    host.ui_maintain(Instant::now());
    let packets = sent(&mut host, 1);
    let [ToClient::UiPauseEntries { game, .. }] = &packets[..] else {
        panic!("{packets:?}");
    };
    assert_eq!(game[0].label.as_deref(), Some("Shop"));
    host.stop_all();
}
