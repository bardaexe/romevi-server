// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The options of an interaction through the resource host: `action`, `canInteract`, `data`, the
//! list, the methods that change them, and what asking costs.

use super::*;
use std::collections::BTreeMap;

/// The interactions player 1's game is told to show after one more step at `now`.
fn shown(host: &mut Host, now: Instant) -> Vec<romevi_session::gameui::Interaction> {
    host.ui_maintain(now);
    sent(host, 1)
        .into_iter()
        .filter_map(|packet| match packet {
            ToClient::UiInteractions { set, .. } => Some(set),
            _ => None,
        })
        .flatten()
        .collect()
}

fn errors(host: &mut Host) -> Vec<String> {
    host.runtime.errors.drain(..).collect()
}

fn step(now: Instant, steps: u32) -> Instant {
    now + crate::world::gameui::MAINTAIN_EVERY * steps
}

#[test]
fn an_option_s_action_runs_with_its_id_and_data_and_the_hook_names_it() {
    let fixture = Fixture::new();
    let mut host = shop(
        &fixture,
        "local counter = Interaction.Create(Vector3(1.0, 0.0, 10.0), { { \
            id = 'buy_coffee', label = 'Buy a coffee', data = { price = 4 }, \
            action = function(player, interaction, option, target) \
                seen('action', player.Id, interaction.Id, option.id, option.data.price, target.x) \
                option.data.price = 5 \
            end } }) \
         Interaction.OnUsed(function(interaction, player, at, option) \
            seen('used', option.id, interaction:GetOption('buy_coffee').data.price) end)",
    );
    let now = Instant::now();
    let prompt = shown(&mut host, now).remove(0);
    assert_eq!(prompt.label, "Buy a coffee");
    let id = prompt.id;
    report(
        &mut host,
        1,
        ToServer::UiUsed {
            id,
            at: None,
            option: None,
        },
    );
    let seen = seen_named(&mut host);
    assert_eq!(
        seen,
        [
            (
                "action".to_owned(),
                vec![
                    json!(1),
                    json!(id),
                    json!("buy_coffee"),
                    json!(4),
                    json!(1.0)
                ]
            ),
            ("used".to_owned(), vec![json!("buy_coffee"), json!(5)]),
        ]
    );
    assert!(errors(&mut host).is_empty());
}

#[test]
fn a_game_that_shows_the_options_itself_names_the_one_pressed() {
    let fixture = Fixture::new();
    let mut host = shop(
        &fixture,
        "local door = Interaction.Create(Vector3(1.0, 0.0, 10.0), { \
            { id = 'open', label = 'Open', enabled = false, description = 'You need a key', \
              action = function() seen('open') end }, \
            { id = 'knock', label = 'Knock', action = function(_, _, option) seen(option.id) end } }, \
            { label = 'The back door' }) \
         Command.Register('unlock', function() door:SetOption('open', { enabled = true }) end)",
    );
    let now = Instant::now();
    let offers = |host: &mut Host, now| {
        host.ui_maintain(now);
        let packets = sent(host, 1).into_iter();
        let sent = packets.filter_map(|packet| match packet {
            ToClient::UiInteractions { options, .. } => Some(options),
            _ => None,
        });
        sent.flatten().last().expect("the options were sent")
    };
    let door = offers(&mut host, now);
    assert_eq!(door.title.as_deref(), Some("The back door"));
    let press = |host: &mut Host, option| {
        let (id, at, option) = (door.of, None, Some(option));
        report(host, 1, ToServer::UiUsed { id, at, option });
        seen_named(host)
    };
    assert!(door.options[0].greyed && !door.options[1].greyed);
    assert!(press(&mut host, door.options[0].key).is_empty());
    assert_eq!(press(&mut host, door.options[1].key)[0].0, "knock");
    run(&mut host, "unlock");
    let unlocked = offers(&mut host, step(now, 1));
    assert_eq!(unlocked.of, door.of);
    assert!(!unlocked.options[0].greyed);
    assert_eq!(press(&mut host, door.options[0].key)[0].0, "open");
}

#[test]
fn can_interact_hides_an_option_and_has_the_last_word() {
    let fixture = Fixture::new();
    let mut host = shop(
        &fixture,
        "local open, asked = false, 0 \
         Interaction.Create(Vector3(1.0, 0.0, 10.0), { \
            { id = 'buy', label = 'Buy', action = function() seen('buy') end }, \
            { id = 'rob', label = 'Rob', \
              canInteract = function(player, interaction, option) asked = asked + 1 return open and option.id == 'rob' end, \
              action = function() seen('rob') end } }) \
         Command.Register('open', function() open = true end) \
         Command.Register('shut', function() open = false end) \
         Command.Register('asked', function() seen('asked', asked) end)",
    );
    let now = Instant::now();
    assert_eq!(shown(&mut host, now)[0].label, "Buy");
    run(&mut host, "open");
    // Ten steps are a second: asked once more, no more often.
    for steps in 1..=10 {
        shown(&mut host, step(now, steps));
    }
    let later = now + Duration::from_secs(2);
    host.ui_maintain(later);
    let prompts = shown(&mut host, step(later, 1));
    assert_eq!(prompts.last().map(|p| p.label.as_str()), Some("Interact"));
    run(&mut host, "asked");
    let seen = seen_named(&mut host);
    assert!(seen[0].1[0].as_u64().unwrap() <= 3, "{seen:?}");
    // Rob is in the list, but shut when it is chosen: nobody hears of it.
    let id = prompts.last().unwrap().id;
    report(
        &mut host,
        1,
        ToServer::UiUsed {
            id,
            at: None,
            option: None,
        },
    );
    let serial = opened(&mut host).serial;
    run(&mut host, "shut");
    report(&mut host, 1, ToServer::UiMenuSelected { serial, row: 1 });
    assert!(seen_named(&mut host).is_empty());
    assert_eq!(shown(&mut host, step(later, 2))[0].label, "Buy");
}

#[test]
fn errors_name_the_option_and_a_failing_can_interact_is_told_once() {
    let fixture = Fixture::new();
    let mut host = shop(
        &fixture,
        "Interaction.Create(Vector3(1.0, 0.0, 10.0), { \
            { id = 'bad', label = 'Bad', canInteract = function() error('no idea') end }, \
            { id = 'slow', label = 'Slow', canInteract = function() while true do end end }, \
            { id = 'waits', label = 'Waits', canInteract = function() Thread.Wait(5) return true end }, \
            { id = 'word', label = 'Word', canInteract = function() return 'yes' end }, \
            { id = 'go', label = 'Go', action = function() error('broken') end } }) \
         Interaction.OnUsed(function(_, _, _, option) seen('used', option.id) end)",
    );
    let now = Instant::now();
    let prompt = shown(&mut host, now).remove(0);
    assert_eq!(prompt.label, "Go");
    // The time for questions may end a step: a few more ask the rest.
    for steps in 1..=5 {
        shown(&mut host, step(now, steps));
    }
    let told = errors(&mut host);
    let about = |id: &str| told.iter().filter(|e| e.contains(id)).count();
    assert_eq!(told.len(), 3, "{told:?}");
    assert_eq!(
        (about("'bad'"), about("'slow'"), about("'waits'")),
        (1, 1, 1)
    );
    assert!(
        told.iter().all(|e| e.starts_with("shop/interaction ")),
        "{told:?}"
    );
    assert!(told.iter().any(|e| e.contains("no idea")));
    assert!(
        told.iter()
            .any(|e| e.contains("canInteract has to answer at once"))
    );
    host.ui_maintain(now + Duration::from_secs(60));
    assert!(errors(&mut host).is_empty());
    report(
        &mut host,
        1,
        ToServer::UiUsed {
            id: prompt.id,
            at: None,
            option: None,
        },
    );
    let told = errors(&mut host);
    assert!(
        told.len() == 1 && told[0].contains("option 'go'") && told[0].contains("broken"),
        "{told:?}"
    );
    assert_eq!(seen_named(&mut host).len(), 1);
}

#[test]
fn an_action_may_wait_and_open_a_menu() {
    let fixture = Fixture::new();
    let mut host = shop(
        &fixture,
        "local menu = Menu.Create({ title = 'Coffee', items = { { id = 1, label = 'Latte' } } }) \
         Interaction.Create(Vector3(1.0, 0.0, 10.0), { \
            { id = 'look', label = 'Look', action = function(player) seen('open', menu:Open(player)) end }, \
            { id = 'talk', label = 'Talk' } }) \
         Interaction.Create(Vector3(1.0, 0.0, 10.0), { \
            { id = 'wait', label = 'Wait', action = function() Thread.Wait(1) error('late') end } })",
    );
    let now = Instant::now();
    let prompts = shown(&mut host, now);
    let id_of = |label: &str| prompts.iter().find(|p| p.label == label).unwrap().id;
    let id = id_of("Interact");
    report(
        &mut host,
        1,
        ToServer::UiUsed {
            id,
            at: None,
            option: None,
        },
    );
    let serial = opened(&mut host).serial;
    report(&mut host, 1, ToServer::UiMenuSelected { serial, row: 0 });
    let packets = sent(&mut host, 1);
    let place = |wanted: fn(&ToClient) -> bool| packets.iter().position(wanted).unwrap();
    assert!(
        place(|p| matches!(p, ToClient::UiMenuClose { .. }))
            < place(|p| matches!(p, ToClient::UiMenu(_)))
    );
    assert_eq!(seen_named(&mut host)[0].1[0], json!(true));
    let id = id_of("Wait");
    report(
        &mut host,
        1,
        ToServer::UiUsed {
            id,
            at: None,
            option: None,
        },
    );
    assert!(errors(&mut host).is_empty());
    // An error after a wait still names the option.
    host.runtime
        .tick(Duration::from_millis(50), Duration::from_secs(1));
    let told = errors(&mut host);
    assert!(
        told.len() == 1 && told[0].contains("option 'wait'") && told[0].contains("late"),
        "{told:?}"
    );
}

#[test]
fn options_are_added_changed_and_removed_by_id() {
    let fixture = Fixture::new();
    let mut host = shop(
        &fixture,
        "local counter = Interaction.Create(Vector3(1.0, 0.0, 10.0), { { label = 'One' } }) \
         local function ids() local out = {} \
            for i, option in ipairs(counter:GetOptions()) do out[i] = option.id end return table.concat(out, ' ') end \
         seen('made', ids()) \
         local two = counter:AddOption({ id = 'two', label = 'Two', data = { n = 1 } }) \
         seen('added', ids(), two.data.n, counter:GetOption('three') == nil) \
         seen('twice', pcall(counter.AddOption, counter, { id = 'two', label = 'Again' })) \
         seen('unknown', pcall(counter.SetOption, counter, 'two', { lable = 'x' })) \
         seen('bad', pcall(counter.SetOption, counter, 'two', { label = 'New', hold = 5 }), two.label) \
         counter:SetOption('two', { label = 'Deux', data = { n = 2 } }) \
         seen('changed', two.label, two.data.n) \
         seen('removed', counter:RemoveOption('option1'), counter:RemoveOption('option1'), ids(), counter:GetLabel())",
    );
    let seen: BTreeMap<String, Vec<serde_json::Value>> =
        seen_named(&mut host).into_iter().collect();
    assert_eq!(seen["made"], [json!("option1")]);
    assert_eq!(seen["added"], [json!("option1 two"), json!(1), json!(true)]);
    assert_eq!(seen["twice"][0], json!(false));
    assert!(
        seen["unknown"][1]
            .as_str()
            .unwrap()
            .contains("Did you mean 'label'")
    );
    assert_eq!(seen["bad"].last(), Some(&json!("Two")));
    assert_eq!(seen["changed"], [json!("Deux"), json!(2)]);
    assert_eq!(
        seen["removed"],
        [json!(true), json!(false), json!("two"), json!("Deux")]
    );
    assert_eq!(shown(&mut host, Instant::now())[0].label, "Deux");
}

#[test]
fn a_single_table_is_one_option_with_one_hint() {
    let fixture = Fixture::new();
    let mut host = shop(
        &fixture,
        "Interaction.Create(Vector3(1.0, 0.0, 10.0), { label = 'Knock', hold = 500, facing = false, enabled = true }) \
         local bell = Interaction.CreateOnModel(-5, { label = 'Ring', offset = Vector3(0.0, 0.5, 1.0) }) \
         seen('made', bell:GetLabel(), #bell:GetOptions(), bell:GetOptions()[1].id) \
         seen('mixed', pcall(Interaction.Create, Vector3(1.0, 0.0, 10.0), { { label = 'A' }, label = 'B' })) \
         seen('empty', #Interaction.Create(Vector3(90.0, 0.0, 10.0), {}):GetOptions())",
    );
    let hints = host.printed.iter().filter(|(_, m)| m.contains("a hint"));
    assert_eq!(hints.count(), 1, "{:?}", host.printed);
    let seen = seen_named(&mut host);
    assert_eq!(seen[0].1, [json!("Ring"), json!(1), json!("option1")]);
    assert_eq!(seen[1].1[0], json!(false));
    assert_eq!(seen[2].1, [json!(0)]);
    let prompts = shown(&mut host, Instant::now());
    let named = |label: &str| prompts.iter().find(|p| p.label == label).unwrap();
    assert!(!named("Knock").facing && named("Knock").hold == 500);
    let offset = [0.0, 0.5, 1.0];
    assert!(matches!(named("Ring").target, Target::Model { offset: at, .. } if at == offset));
}

#[test]
fn an_interaction_in_an_area_comes_and_goes_with_who_is_in_it() {
    let fixture = Fixture::new();
    let mut host = shop(
        &fixture,
        "local area = Area.CreateSphere(Vector3(0.0, 0.0, 10.0), 50.0) \
         local all = Interaction.Create(area, { { id = 'leave', label = 'Leave' } }) \
         seen('made', all:GetTarget() == area) \
         Interaction.CreateOnEvery('Vehicle', { { label = 'Lock' } }) \
         seen('kind', pcall(Interaction.CreateOnEvery, 'Cars', { { label = 'Lock' } })) \
         Command.Register('delete', function() area:Delete() seen('left', #Interaction.All()) end)",
    );
    let made = seen_named(&mut host);
    assert_eq!(made[0].1, [json!(true)]);
    assert_eq!(made[1].1[0], json!(false));
    host.runtime
        .tick(Duration::from_millis(50), Duration::from_secs(1));
    let now = Instant::now();
    assert_eq!(shown(&mut host, now)[0].label, "Leave");
    run(&mut host, "delete");
    assert_eq!(seen_named(&mut host)[0].1, [json!(1)]);
}

/// Not a check but a measurement: what `canInteract` costs a server.
/// `cargo test -p romevi-server --release -- --ignored --nocapture cost_of_asking`.
#[test]
#[ignore = "a measurement, run by hand"]
fn cost_of_asking() {
    const PLAYERS: u64 = 100;
    const SECONDS: u32 = 10;
    for (about, x) in [("spread out", "i * 8.0"), ("all in one place", "0.0")] {
        let fixture = Fixture::new();
        let mut host = shop(
            &fixture,
            &format!(
                "local asked, i = 0, 0 \
                Command.Register('more', function() for _ = 1, 25 do i = i + 1 Interaction.Create(Vector3({x}, 0.0, 10.0), {{ \
                {{ id = 'a', label = 'A', canInteract = function(player) asked = asked + 1 return player.Id % 2 == 0 end }}, \
                {{ id = 'b', label = 'B' }}, \
                {{ id = 'c', label = 'C', canInteract = function(player, _, option) asked = asked + 1 return option.data.on end, data = {{ on = true }} }} }}) end end) \
                Command.Register('asked', function() seen('asked', asked) end)"
            ),
        );
        // A script makes only so many in one go.
        for _ in 0..10 {
            run(&mut host, "more");
        }
        assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
        host.players((1..=PLAYERS).map(player).collect());
        for id in 1..=PLAYERS {
            crate::resources::api::player::spawned(&host.book, id);
        }
        let (start, steps) = (Instant::now(), SECONDS * 10);
        let mut most = Duration::ZERO;
        for index in 0..steps {
            let began = Instant::now();
            host.ui_maintain(step(start, index));
            most = most.max(began.elapsed());
            host.outgoing();
        }
        let took = start.elapsed();
        run(&mut host, "asked");
        let asked = seen_named(&mut host).pop().unwrap().1[0].clone();
        println!(
            "{about}: 250 interactions, {PLAYERS} players, {SECONDS} s of server time: {took:?} in all, \
             the longest step {most:?}, {asked} questions"
        );
        host.stop_all();
    }
}
