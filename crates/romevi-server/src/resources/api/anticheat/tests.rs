// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `AntiCheat` from scripts, against a server with a player on it.
use std::sync::Arc;
use std::time::Duration;

use romevi_guard_api::signal::Category;
use romevi_session::VERSION;
use serde_json::json;

use crate::app::Hub;
use crate::guard::flagged::Flagged;
use crate::guard::flags::{State, Who};
use crate::resources::exchange::{PlayerList, Seen};
use crate::resources::host::Host;
use crate::resources::tests::{Fixture, grant, seen};
use crate::{Server, ServerOptions};

/// A server with one player (id 1) and a host that runs the resource `judge` with `script`.
fn running(fixture: &Fixture, script: &str) -> (Server, Host) {
    fixture.resource("judge", "scripts = ['server.lua']", script);
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let hub = &server.shared;
    let (member, _) = hub.join(&format!("JOIN {VERSION} guest p1 -")).unwrap();
    assert_eq!(member.id.get(), 1);
    // The seat stays held for the test.
    std::mem::forget(member);
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["judge".into()],
        Some(Arc::downgrade(hub)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    follow(hub, &mut host);
    (server, host)
}

/// The host learns who is on the server.
fn follow(hub: &Hub, host: &mut Host) {
    let mut list = PlayerList::default();
    hub.world(|world| Seen::read(hub, world, &mut list))
        .tell(host);
}

fn live(hub: &Hub) {
    let mut variables = hub.convars.write().unwrap();
    variables.insert("anticheat_mode".into(), "live".into());
}

/// The player stands at `coords`, and the runtime goes on a turn.
fn stands(host: &mut Host, coords: [f32; 3]) {
    let mut player = crate::resources::tests::player(1);
    player.coords = Some(coords);
    host.players(vec![player]);
    host.runtime
        .tick(Duration::from_millis(1), Duration::from_secs(1));
    host.outgoing();
}

/// Runs the resource's command `line`, and gives what it reported.
fn run(host: &mut Host, line: &str) -> Vec<Vec<serde_json::Value>> {
    host.console(line).unwrap();
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    seen(host)
}

#[test]
fn a_report_flags_no_higher_than_the_resource_is_trusted() {
    let fixture = Fixture::new();
    let (server, mut host) = running(
        &fixture,
        "Command.Register('report', function(_, args)
            seen(AntiCheat.Report(1, 'odd purchase', { level = args[1], details = { item = 'x' } }))
            seen(AntiCheat.GetFlag(1, 'resource'), AntiCheat.GetFlags(1))
        end)",
    );
    let hub = &server.shared;
    // Recording only: taken, and no flag.
    let said = run(&mut host, "report proof");
    assert_eq!(
        said,
        [
            vec![json!(true), json!(null)],
            vec![json!("clean"), json!({})]
        ]
    );
    live(hub);
    let flagged = json!({ "resource": "watch" });
    assert_eq!(run(&mut host, "report note")[1][0], json!("clean"));
    assert_eq!(run(&mut host, "report proof")[1], [json!("watch"), flagged]);
    let mut variables = hub.convars.write().unwrap();
    variables.insert("anticheat_trust_strong".into(), "judge".into());
    drop(variables);
    assert_eq!(run(&mut host, "report proof")[1][0], json!("suspect"));
}

#[test]
fn too_many_reports_and_ones_about_nobody_are_refused_with_why() {
    let fixture = Fixture::new();
    let (_server, mut host) = running(
        &fixture,
        "Command.Register('many', function()
            local taken, last, why = 0, nil, nil
            for i = 1, 25 do
                local ok, reason = AntiCheat.Report(1, 'again')
                if ok then taken = taken + 1 else last, why = ok, reason end
            end
            seen(taken, last, why)
            seen(AntiCheat.Report(99, 'nobody'))
            seen(pcall(AntiCheat.Report, 1, ''))
            seen((pcall(AntiCheat.Report, 1, 'x', { level = 'sure' })))
            seen((pcall(AntiCheat.Report, 1, 'x', { details = string.rep('x', 2000) })))
        end)",
    );
    let said = run(&mut host, "many");
    assert_eq!(said[0], [json!(20), json!(false), json!("rate")]);
    assert_eq!(said[1], [json!(false), json!("gone")]);
    for refused in &said[2..] {
        assert_eq!(refused[0], json!(false));
    }
}

#[test]
fn a_flag_that_rises_is_heard_with_its_category_and_state_alone() {
    let fixture = Fixture::new();
    let (_server, mut host) = running(
        &fixture,
        "AntiCheat.OnFlag(function(player, flag) seen(player.Id, flag) end)",
    );
    let flagged = |seat, rose| Flagged {
        seat,
        who: Who::Seat(seat),
        category: Category::Combat,
        state: State::Suspect,
        rose,
        action: None,
    };
    host.flagged(&flagged(1, true));
    host.flagged(&flagged(1, false));
    host.flagged(&flagged(9, true));
    host.outgoing();
    let flag = json!({ "category": "combat", "state": "suspect" });
    assert_eq!(seen(&mut host), [[json!(1), flag]]);
}

#[test]
fn clearing_flags_needs_the_owner_s_leave() {
    let fixture = Fixture::new();
    let (server, mut host) = running(
        &fixture,
        "Command.Register('flag', function() AntiCheat.Report(1, 'x') end)
        Command.Register('clear', function(_, args)
            local ok, answer = pcall(AntiCheat.Clear, 1, args[1])
            if ok then seen(ok, answer) else seen(ok) end
        end)",
    );
    live(&server.shared);
    run(&mut host, "flag");
    assert_eq!(run(&mut host, "clear")[0][0], json!(false));
    grant(&host, "add_ace resource.judge anticheat.clear allow");
    let answers = |host: &mut Host, line| run(host, line)[0].clone();
    assert_eq!(
        answers(&mut host, "clear movement"),
        [json!(true), json!(false)]
    );
    assert_eq!(
        answers(&mut host, "clear resource"),
        [json!(true), json!(true)]
    );
    assert_eq!(answers(&mut host, "clear"), [json!(true), json!(false)]);
}

#[test]
fn exemptions_are_given_listed_ended_and_go_with_their_resource() {
    let fixture = Fixture::new();
    let (server, mut host) = running(
        &fixture,
        "Command.Register('exempt', function()
            local one = AntiCheat.Exempt(1, 'flight')
            local two = AntiCheat.Exempt(1, 'speed', { duration = 60000 })
            seen(one ~= nil, one:IsActive(), #AntiCheat.GetExemptions(1))
            seen(one:End(), one:End(), one:IsActive(), AntiCheat.GetExemptions(1)[1] == two)
            seen(AntiCheat.Exempt(99, 'flight'))
            seen((pcall(AntiCheat.Exempt, 1, 'winning')))
            seen((pcall(AntiCheat.Exempt, 1, 'speed', { duration = 0 })))
        end)",
    );
    let said = run(&mut host, "exempt");
    assert_eq!(said[0], [json!(true), json!(true), json!(2)]);
    assert_eq!(
        said[1],
        [json!(true), json!(false), json!(false), json!(true)]
    );
    assert_eq!(said[2], [json!(null)]);
    assert_eq!((&said[3][0], &said[4][0]), (&json!(false), &json!(false)));
    assert_eq!(server.shared.exemptions_of(1).len(), 1);
    host.console("stop judge").unwrap();
    assert!(server.shared.exemptions_of(1).is_empty());
}

#[test]
fn an_area_exempts_whoever_is_inside_until_it_is_deleted() {
    let fixture = Fixture::new();
    let (server, mut host) = running(
        &fixture,
        "local zone = Area.CreateSphere(Vector3(0.0, 0.0, 10.0), 50.0)
        local exemption
        Command.Register('zone', function() exemption = AntiCheat.ExemptArea(zone, 'flight') end)
        Command.Register('delete', function()
            seen(exemption:IsActive())
            zone:Delete()
            seen(exemption:IsActive(), exemption:End())
        end)",
    );
    let hub = &server.shared;
    run(&mut host, "zone");
    assert!(hub.exemptions_of(1).is_empty(), "nowhere yet");
    stands(&mut host, [0.0, 0.0, 10.0]);
    assert_eq!(hub.exemptions_of(1).len(), 1);
    stands(&mut host, [500.0, 0.0, 10.0]);
    assert!(hub.exemptions_of(1).is_empty());
    stands(&mut host, [0.0, 0.0, 10.0]);
    let said = run(&mut host, "delete");
    assert_eq!(said, [vec![json!(true)], vec![json!(false), json!(false)]]);
    assert!(hub.exemptions_of(1).is_empty());
}

#[test]
fn a_call_no_page_makes_is_a_report() {
    let fixture = Fixture::new();
    std::fs::create_dir_all(fixture.0.join("judge/ui")).unwrap();
    std::fs::write(fixture.0.join("judge/ui/index.html"), "<p>hi</p>").unwrap();
    fixture.resource(
        "judge",
        "scripts = ['server.lua']
        ui_page = 'ui/index.html'
        files = ['ui/index.html']",
        "AntiCheat.SetTripwire('addMoney')
        Nui.OnCallback('close', function() return true end)
        Command.Register('flags', function() seen(AntiCheat.GetFlags(1)) end)",
    );
    let script = std::fs::read_to_string(fixture.0.join("judge/server.lua")).unwrap();
    let manifest = std::fs::read_to_string(fixture.0.join("judge/manifest.toml")).unwrap();
    let (server, mut host) = running(&fixture, "");
    std::fs::write(fixture.0.join("judge/server.lua"), script).unwrap();
    std::fs::write(fixture.0.join("judge/manifest.toml"), manifest).unwrap();
    host.console("refresh").unwrap();
    live(&server.shared);
    let call = |name: &str| {
        format!(r#"{{"t":"nui.callback","resource":"judge","name":"{name}","id":1,"body":null}}"#)
    };
    host.push(1, call("close").as_bytes()).unwrap();
    assert_eq!(run(&mut host, "flags"), [[json!({})]]);
    host.push(1, call("addMoney").as_bytes()).unwrap();
    let flagged = json!({ "resource": "watch" });
    assert_eq!(run(&mut host, "flags"), [[flagged]]);
}
