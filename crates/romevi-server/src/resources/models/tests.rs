// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Model` and the bones of entities through the resource host: a model a script asks about is
//! asked of a game, and what the game says reaches the script and turns with the entity.

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, SEEN, player, seen_named};
use romevi_session::Order;
use romevi_session::model::{Ask, Bone, Facts};
use romevi_session::packet::ToServer;
use serde_json::json;
use std::time::{Duration, Instant};

const CAR: u64 = 0x1234;

const SCRIPT: &str = r#"
    local car = Vehicle.Create(0x1234, Vector3(10.0, 20.0, 1.0), 90.0)
    seen('before', Model.IsKnown(0x1234), Model.GetSize(0x1234) == nil,
        car:GetBonePosition('boot') == nil)
    Thread.Create(function()
        seen('learned', Model.Learn(0x1234):Await())
        local low, high = car:GetSize()
        seen('size', low.y, high.y, table.concat(Model.GetBones(0x1234), ' '))
        local boot = Model.GetBone(0x1234, 'BOOT')
        seen('boot', boot.name, boot.index, boot.parent, boot.offset.y)
        seen('none', Model.GetBone(0x1234, 'wing') == nil, car:GetBonePosition('wing') == nil)
        -- Behind a car that faces west is east.
        local at, turn = car:GetBonePosition('boot')
        seen('at', math.round(at.x), math.round(at.y), math.round(at.z), math.round(turn.z))
        local beside = car:GetBonePosition('boot', Vector3(1.0, 0.0, 0.0))
        seen('beside', math.round(beside.x), math.round(beside.y))
        car:AskBone('boot'):Then(nil, function(why) seen('nobody', why) end)
    end)
"#;

/// The models player 1's game is asked for.
fn asked(host: &Host) -> Vec<u64> {
    host.queues[&1]
        .iter()
        .filter_map(|order| match order {
            Order::Model(Ask { model }) => Some(*model),
            _ => None,
        })
        .collect()
}

#[test]
fn a_model_is_learned_from_a_game_and_its_bones_turn_with_the_car() {
    let fixture = Fixture::new();
    fixture.resource(
        "trunk",
        "scripts = ['server.lua']",
        &format!("{SEEN}\n{SCRIPT}"),
    );
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["trunk".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    let before = vec![json!(false), json!(true), json!(true)];
    // What a script printed comes with what it sent.
    host.outgoing();
    let errors = &host.runtime.errors;
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(seen_named(&mut host), [("before".to_owned(), before)]);
    host.players(vec![player(1)]);
    host.models_maintain(Instant::now());
    assert!(asked(&host).is_empty(), "nobody is in the world yet");
    host.in_world(1, true);
    host.models_maintain(Instant::now());
    assert_eq!(asked(&host), [CAR]);
    let facts = Facts {
        model: CAR,
        size: Some([[-1.0, -2.5, -0.5], [1.0, 2.5, 1.0]]),
        bones: vec![
            Bone("chassis".into(), -1, [0.0; 3], [0.0; 3]),
            Bone("boot".into(), 0, [0.0, -2.0, 1.0], [0.0; 3]),
        ],
    };
    let told = ToServer::Model(facts).encode().unwrap();
    host.push(1, &told).unwrap();
    // The thread looks again after its wait.
    let mut seen = Vec::new();
    for tick in 1..10 {
        host.runtime.tick(
            Duration::from_millis(tick * 100),
            Duration::from_millis(100),
        );
        host.outgoing();
        seen.extend(seen_named(&mut host));
    }
    let all = |name: &str| {
        let found = seen.iter().find(|(seen, _)| seen == name);
        found.map(|(_, values)| values.clone()).unwrap_or_default()
    };
    let errors = &host.runtime.errors;
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(all("learned"), [json!(true)], "{seen:?}");
    assert_eq!(
        all("size"),
        [json!(-2.5), json!(2.5), json!("chassis boot")]
    );
    let boot = [json!("boot"), json!(1), json!("chassis"), json!(-2.0)];
    assert_eq!(all("boot"), boot);
    assert_eq!(all("none"), [json!(true), json!(true)]);
    let rounded = |values: Vec<serde_json::Value>| {
        let numbers = values.iter().map(|value| value.as_f64().unwrap() as i64);
        numbers.collect::<Vec<i64>>()
    };
    assert_eq!(rounded(all("at")), [12, 20, 2, 90]);
    assert_eq!(rounded(all("beside")), [12, 21]);
    assert_eq!(all("nobody"), [json!("no game simulates it now")]);
    host.stop_all();
}
