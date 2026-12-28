// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The entries resources put in apps: where they show, what a player's act does to the view, what
//! resources hear, their limits, and the same on a game that shows no lists of the server's.

use romevi_session::packet::ToClient;
use romevi_session::phone::apps::{Act, Content, Done, Row, RowKind, Shown, View};
use romevi_session::phone::{MAX_LIST, Screen};
use serde_json::{Value, json};

use super::super::entries::{MAX_ENTRIES, MAX_ENTRIES_APP, MAX_LINES, MAX_OPTIONS, OptionSpec};
use super::*;

const MINE: &str = "garage";

pub(super) fn entry(label: &str) -> EntrySpec {
    EntrySpec {
        label: label.into(),
        ..EntrySpec::default()
    }
}

fn option(label: &str) -> OptionSpec {
    OptionSpec {
        label: label.into(),
        ..OptionSpec::default()
    }
}

fn stock(word: &str) -> Target {
    Target::Stock(word.into())
}

/// A registry whose player's game shows the apps.
pub(super) fn showing() -> Registry {
    let mut registry = registry();
    registry.supports_apps(PLAYER, true);
    registry
}

fn add(registry: &mut Registry, app: Target, spec: EntrySpec) -> u32 {
    registry.add_entry(true, PLAYER, MINE, app, spec).unwrap()
}

/// What the game was told of the apps since the last time.
pub(super) fn told(registry: &mut Registry) -> Vec<ToClient> {
    registry.flush(&Defaults::default());
    let packets = registry.take_packets();
    packets.into_iter().map(|(_, packet)| packet).collect()
}

fn view(registry: &mut Registry) -> View {
    let views = told(registry).into_iter().rev();
    let mut views = views.filter_map(|packet| match packet {
        ToClient::PhoneView(view) => Some(view),
        _ => None,
    });
    views.next().expect("a view was sent")
}

fn tile(registry: &mut Registry, label: &str) -> u32 {
    let setup = sent(registry).unwrap();
    setup.apps.iter().find(|app| app.label == label).unwrap().id
}

fn open(registry: &mut Registry, tile: u32) {
    let opened = event(Kind::Opened, Target::App(tile), 0, false);
    registry.event(PLAYER, opened, Instant::now());
}

fn act(registry: &mut Registry, view: &View, act: Act) {
    let done = Done {
        app: view.app,
        serial: view.serial,
        act,
    };
    registry.acted(PLAYER, done, Instant::now());
}

/// The hooks that fired since the last time, but the framework's own.
fn heard(registry: &mut Registry) -> Vec<(&'static str, Vec<Value>)> {
    let fired = registry.take_fired();
    let hooks = fired.iter().map(Fired::hook);
    hooks
        .filter(|(hook, _)| !hook.starts_with("romevi:"))
        .collect()
}

fn labels(view: &View) -> Vec<&str> {
    view.rows.iter().map(|row| row.label.as_str()).collect()
}

#[test]
fn an_entry_puts_the_server_s_list_in_the_stock_app_s_place() {
    let mut registry = showing();
    let mechanic = add(&mut registry, stock("contacts"), entry("Mechanic"));
    let setup = sent(&mut registry).unwrap();
    assert!(setup.hidden.contains(&"contacts".to_owned()));
    let contacts = setup.apps.iter().find(|app| app.label == "Contacts");
    let contacts = contacts.unwrap();
    assert_eq!(contacts.screen, Screen::None, "the game shows it itself");
    let list = Shown {
        app: contacts.id,
        content: Content::List,
    };
    let packets = told(&mut registry);
    assert!(packets.contains(&ToClient::PhoneApps { apps: vec![list] }));

    open(&mut registry, contacts.id);
    let shown = view(&mut registry);
    assert_eq!(
        (shown.title.as_str(), labels(&shown)),
        ("Contacts", vec!["Mechanic"])
    );
    assert!(registry.remove_entry(MINE, mechanic));
    let setup = sent(&mut registry).unwrap();
    assert!(
        !setup.apps.iter().any(|app| app.id == contacts.id),
        "without an entry the list is gone"
    );
}

#[test]
fn an_entry_opens_and_its_options_are_heard_by_their_place() {
    let mut registry = showing();
    let mut spec = entry("Mechanic");
    spec.dot = true;
    spec.options = vec![
        OptionSpec {
            call: true,
            ..option("Call")
        },
        option("Message"),
    ];
    let mechanic = add(&mut registry, stock("contacts"), spec);
    let contacts = tile(&mut registry, "Contacts");
    open(&mut registry, contacts);
    let list = view(&mut registry);
    assert!(list.rows[0].dot);
    heard(&mut registry);

    act(&mut registry, &list, Act::Row(mechanic));
    let word = json!("contacts");
    let args = |option: u32| {
        vec![
            json!(PLAYER),
            word.clone(),
            json!(mechanic),
            json!(option),
            json!(""),
        ]
    };
    assert_eq!(
        heard(&mut registry),
        [("Phone.OnEntryPicked", args(0))],
        "the entry, by its number"
    );
    let opened = view(&mut registry);
    assert!(opened.back);
    assert_eq!(labels(&opened), ["Call", "Message"]);

    act(&mut registry, &opened, Act::Row(opened.rows[0].key));
    assert_eq!(
        heard(&mut registry),
        [
            ("Phone.OnOptionPicked", args(1)),
            ("Phone.OnCalled", args(1))
        ]
    );
    act(&mut registry, &opened, Act::Back);
    let back = view(&mut registry);
    assert!(!back.back && !back.rows[0].dot, "seen, so not new any more");
}

#[test]
fn an_act_counts_only_in_the_view_the_player_was_shown() {
    let mut registry = showing();
    let grey = EntrySpec {
        disabled: true,
        ..entry("Closed")
    };
    let first = add(&mut registry, stock("news"), entry("First"));
    let closed = add(&mut registry, stock("news"), grey);
    let news = tile(&mut registry, "News");
    open(&mut registry, news);
    let list = view(&mut registry);
    heard(&mut registry);
    let stale = View {
        serial: list.serial.wrapping_sub(1),
        ..list.clone()
    };
    act(&mut registry, &stale, Act::Row(first));
    act(&mut registry, &list, Act::Row(closed));
    act(&mut registry, &list, Act::Row(9999));
    act(&mut registry, &list, Act::Button(first));
    act(&mut registry, &list, Act::Text("hello".into()));
    act(&mut registry, &list, Act::Tab(3));
    assert!(heard(&mut registry).is_empty());
}

#[test]
fn an_entry_that_asks_waits_for_its_script() {
    let mut registry = showing();
    let mut spec = entry("Secret");
    spec.asks = true;
    spec.options = vec![OptionSpec {
        asks: true,
        ..option("Enter")
    }];
    let secret = add(&mut registry, stock("messages"), spec);
    let messages = tile(&mut registry, "Messages");
    open(&mut registry, messages);
    let asked = registry.take_fired();
    let ask = asked.iter().map(Fired::hook).next().unwrap();
    assert_eq!(
        ask,
        ("romevi:phoneAsk", vec![json!(PLAYER), json!("messages")])
    );
    let hidden = view(&mut registry);
    assert_eq!(labels(&hidden), [""; 0], "hidden until the script says yes");
    act(&mut registry, &hidden, Act::Row(secret));
    assert!(heard(&mut registry).is_empty());

    registry.allow_entry("another", secret, true, vec![true]);
    assert!(
        told(&mut registry).is_empty(),
        "another resource has no say"
    );
    registry.allow_entry(MINE, secret, true, vec![false]);
    let shown = view(&mut registry);
    assert_eq!(labels(&shown), ["Secret"]);
    act(&mut registry, &shown, Act::Row(secret));
    assert_eq!(
        labels(&view(&mut registry)),
        [""; 0],
        "its option is not there"
    );
}

#[test]
fn what_a_player_writes_is_cleaned_and_only_heard() {
    let mut registry = showing();
    let mut spec = entry("Office");
    spec.write = true;
    spec.delete = true;
    let office = add(&mut registry, stock("messages"), spec);
    let messages = tile(&mut registry, "Messages");
    open(&mut registry, messages);
    let list = view(&mut registry);
    act(&mut registry, &list, Act::Row(office));
    let opened = view(&mut registry);
    heard(&mut registry);
    act(&mut registry, &opened, Act::Text("  hello\u{7}  ".into()));
    act(&mut registry, &opened, Act::Text("   ".into()));
    let hooks = heard(&mut registry);
    assert_eq!(hooks.len(), 1, "an empty text is nothing: {hooks:?}");
    let (hook, args) = &hooks[0];
    assert_eq!(*hook, "Phone.OnWritten");
    assert_eq!(args[4], json!("hello"));
    let delete = opened.rows.iter().find(|row| row.label == "Delete");
    act(&mut registry, &opened, Act::Row(delete.unwrap().key));
    assert_eq!(heard(&mut registry)[0].0, "Phone.OnEntryDelete");
    assert!(told(&mut registry).is_empty(), "nothing changes by itself");

    let line = Line {
        mine: true,
        text: "hello".into(),
        note: String::new(),
    };
    registry.add_line(MINE, office, line).unwrap();
    let rows = view(&mut registry).rows;
    let mine = |row: &&Row| row.kind == RowKind::Mine && row.text == "hello";
    assert_eq!(rows.iter().filter(mine).count(), 1);
}

#[test]
fn the_parts_own_content_stands_in_the_same_list() {
    let mut registry = showing();
    let boss = Contact {
        id: "boss".into(),
        name: "Boss".into(),
        actions: vec![],
    };
    registry
        .set_contacts(PLAYER, "r", None, vec![boss])
        .unwrap();
    add(&mut registry, stock("contacts"), entry("Mechanic"));
    let contacts = tile(&mut registry, "Contacts");
    open(&mut registry, contacts);
    let list = view(&mut registry);
    assert_eq!(labels(&list), ["Mechanic", "Boss"]);
    heard(&mut registry);
    act(&mut registry, &list, Act::Row(list.rows[1].key));
    let hooks = heard(&mut registry);
    assert_eq!(hooks[0].0, "Phone.OnContactSelected");
    assert_eq!(hooks[0].1, [json!(PLAYER), json!("boss")]);
}

#[test]
fn a_long_list_turns_and_the_order_counts() {
    let mut registry = showing();
    for n in 0..MAX_ENTRIES_APP {
        add(&mut registry, stock("news"), entry(&format!("Article {n}")));
    }
    let top = EntrySpec {
        order: -1,
        ..entry("Top")
    };
    let over = registry.add_entry(true, PLAYER, MINE, stock("news"), top.clone());
    assert_eq!(over, Err(LIMIT));
    registry
        .add_entry(true, PLAYER, "other", stock("news"), top)
        .unwrap();
    let news = tile(&mut registry, "News");
    open(&mut registry, news);
    let first = view(&mut registry);
    assert_eq!(labels(&first)[..2], ["Top", "Article 0"]);
    let more = first.rows.last().unwrap();
    act(&mut registry, &first, Act::Row(more.key));
    let second = view(&mut registry);
    assert_eq!(second.rows[0].label, "Earlier");
    assert_eq!(second.rows[1].label, "Article 37", "38 entries a view");
}

#[test]
fn entries_have_limits_and_go_with_their_resource() {
    let mut registry = showing();
    let refused = |registry: &mut Registry, app: &str, spec: EntrySpec| {
        registry
            .add_entry(true, PLAYER, MINE, stock(app), spec)
            .unwrap_err()
    };
    assert_eq!(refused(&mut registry, "camera", entry("x")), UNSUPPORTED);
    assert_eq!(refused(&mut registry, "news", entry("")), INVALID);
    let mut many = entry("x");
    many.options = vec![option("o"); MAX_OPTIONS + 1];
    assert_eq!(refused(&mut registry, "news", many), LIMIT);
    let apps = ["news", "photos", "weather"];
    for n in 0..MAX_ENTRIES {
        add(&mut registry, stock(apps[n % apps.len()]), entry("x"));
    }
    assert_eq!(refused(&mut registry, "fitness", entry("x")), LIMIT);

    registry.stopped(MINE);
    let kept = add(&mut registry, stock("news"), entry("Kept"));
    for n in 0..=MAX_LINES {
        let line = Line {
            text: n.to_string(),
            ..Line::default()
        };
        registry.add_line(MINE, kept, line).unwrap();
    }
    assert!(!registry.remove_entry("other", kept), "not its entry");
    let news = tile(&mut registry, "News");
    open(&mut registry, news);
    let list = view(&mut registry);
    assert_eq!(labels(&list), ["Kept"]);
    assert_eq!(list.rows[0].text, MAX_LINES.to_string(), "the last message");
}

#[test]
fn a_game_that_shows_no_lists_gets_them_on_the_borrowed_screen() {
    let mut registry = registry();
    let mut spec = entry("Mechanic");
    spec.options = vec![option("Call")];
    let mechanic = add(&mut registry, stock("contacts"), spec);
    let screen = |registry: &mut Registry| {
        let setup = sent(registry).unwrap();
        let Screen::Settings(rows) = &setup.apps[0].screen else {
            panic!("no list screen: {setup:?}");
        };
        (setup.apps[0].id, rows.list.clone())
    };
    let (contacts, list) = screen(&mut registry);
    assert_eq!(list, ["Mechanic"]);
    assert!(list.len() <= MAX_LIST);
    open(&mut registry, contacts);
    let chosen = event(Kind::Selected, Target::App(contacts), 0, true);
    registry.event(PLAYER, chosen, Instant::now());
    let hooks = heard(&mut registry);
    let (hook, args) = hooks.last().unwrap();
    assert_eq!((*hook, &args[2]), ("Phone.OnEntryPicked", &json!(mechanic)));
    assert_eq!(screen(&mut registry).1, ["Call", "Back"]);
    assert!(
        registry.take_packets().is_empty(),
        "it is sent nothing it does not know"
    );
}
