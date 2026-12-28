// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The entities' shared data as resources use it: two real resources in the resource host, on a
//! server whose entities they make, the server's removals handed to them as the resource
//! service hands them.
use crate::resources::{hooks::EntityHooks, host::Host};
use romevi_session::resource::Event;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(1);

/// Two resources, `garage` (which sets the data) and `hud` (which reads and hears it), and the
/// server they run on.
struct Fixture {
    folder: PathBuf,
    server: crate::Server,
}

impl Fixture {
    fn new(garage: &str, hud: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-entity-data-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        for (name, script) in [("garage", garage), ("hud", hud)] {
            let folder = root.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("manifest.toml"), "scripts = ['server.lua']").unwrap();
            std::fs::write(
                folder.join("server.lua"),
                format!("{}\n{script}", crate::resources::tests::SEEN),
            )
            .unwrap();
        }
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        Self {
            folder: root,
            server,
        }
    }

    fn host(&self) -> Host {
        let host = Host::with_world(
            self.folder.clone(),
            self.folder.join("framework.sqlite"),
            vec!["garage".into(), "hud".into()],
            Some(std::sync::Arc::downgrade(&self.server.shared)),
        )
        .unwrap();
        assert!(host.failed.is_empty(), "{:?}", host.failed);
        host
    }

    /// The server removes entity `id` and tells the resources, as its service does.
    fn remove(&self, host: &mut Host, id: u64) {
        let entity = romevi_session::entity::EntityId::new(id).unwrap();
        assert!(self.server.shared.delete_entity(entity));
        let removed = Event::new(
            crate::world::vehicles::REMOVED,
            vec![json!({"entity": id, "reason": "deleted"})],
        )
        .unwrap();
        let mut hooks = EntityHooks::default();
        crate::resources::thread::tell_events(
            &self.server.shared,
            host,
            &mut hooks,
            vec![(0, removed)],
        );
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// Runs a console line, then the turn's outgoing step: what the resources reported.
fn run(host: &mut Host, line: &str) -> Vec<Vec<Value>> {
    host.console(line).unwrap();
    let errors: Vec<String> = host.runtime.errors.iter().cloned().collect();
    assert!(errors.is_empty(), "{errors:#?}");
    host.outgoing();
    crate::resources::tests::seen(host)
}

const GARAGE: &str = r#"
    local function r(ok, why) return ok and 'ok' or why end
    car = Vehicle.Create(0x99, Vector3(10.0, 20.0, 1.0))
    car:SetLifetime('forever')
    Command.Register('make', function() seen('made', car.Id) end)
    Command.Register('set', function()
        local owner = { name = 'acc-1', keys = { 1, 2 } }
        seen('set', r(car:SetData('owner', owner)), r(car:SetData('fuel', 0.5)))
        owner.name = 'changed after'
        local copy = car:GetData('owner')
        copy.name = 'changed copy'
        seen('copy', car:GetData('owner').name)
    end)
    Command.Register('again', function() seen('again', r(car:SetData('fuel', 0.5))) end)
    Command.Register('clearone', function() seen('clearone', r(car:ClearData('fuel'))) end)
    Command.Register('clearall', function() seen('clearall', r(car:ClearData()), next(car:GetAllData()) == nil) end)
    Command.Register('limit', function()
        local fresh = Vehicle.Create(0x99, Vector3(30.0, 20.0, 1.0))
        for i = 1, 256 do assert(fresh:SetData('k' .. i, i)) end
        seen('limit', r(fresh:SetData('one-more', 1)), r(fresh:SetData('k1', 'changed')),
            r(fresh:SetData('k2', nil)), r(fresh:SetData('one-more', 1)))
        fresh:Delete()
    end)
    Command.Register('bad', function()
        seen('bad', (pcall(function() car:SetData('', 1) end)),
            (pcall(function() car:SetData(string.rep('k', 65), 1) end)),
            (pcall(function() car:SetData('k', car) end)),
            (pcall(function() car:SetData('k', string.rep('x', 65536)) end)),
            (pcall(function() car:GetData(7) end)))
    end)
"#;

const HUD: &str = r#"
    local function r(ok, why) return ok and 'ok' or why end
    local kept
    Command.Register('read', function()
        kept = Vehicle.All()[1]
        seen('read', kept:GetData('owner'), kept:GetData('fuel'), kept:GetAllData())
    end)
    Command.Register('gone', function()
        seen('gone', r(kept:SetData('owner', 1)), r(kept:ClearData()), r(kept:ClearData('owner')),
            kept:GetData('owner'), next(kept:GetAllData()) == nil)
    end)
    Entity.OnDataChanged(function(entity, change)
        seen('changed', entity.Id, entity.Kind, change.key, change.value, change.old, change.resource)
    end)
    Entity.OnRemoved(function(entity) seen('removed', entity:GetData('fuel'), entity:GetAllData()) end)
"#;

fn changed(car: &Value, key: &str, value: Value, old: Value) -> Vec<Value> {
    vec![
        json!("changed"),
        car.clone(),
        json!("vehicle"),
        json!(key),
        value,
        old,
        json!("garage"),
    ]
}

#[test]
fn data_is_shared_by_every_resource_and_heard_once_per_change() {
    let fixture = Fixture::new(GARAGE, HUD);
    let mut host = fixture.host();
    let car = run(&mut host, "make")[0][1].clone();
    let owner = json!({ "name": "acc-1", "keys": [1, 2] });
    assert_eq!(
        run(&mut host, "set"),
        vec![
            vec![json!("set"), json!("ok"), json!("ok")],
            vec![json!("copy"), json!("acc-1")],
            changed(&car, "owner", owner.clone(), Value::Null),
            changed(&car, "fuel", json!(0.5), Value::Null),
        ]
    );
    assert_eq!(
        run(&mut host, "read"),
        vec![vec![
            json!("read"),
            owner.clone(),
            json!(0.5),
            json!({ "owner": owner, "fuel": 0.5 })
        ]]
    );
    // The same value again is no change.
    assert_eq!(
        run(&mut host, "again"),
        vec![vec![json!("again"), json!("ok")]]
    );
    assert_eq!(
        run(&mut host, "clearone"),
        vec![
            vec![json!("clearone"), json!("ok")],
            changed(&car, "fuel", Value::Null, json!(0.5)),
        ]
    );
    assert_eq!(
        run(&mut host, "clearall"),
        vec![
            vec![json!("clearall"), json!("ok"), json!(true)],
            changed(&car, "owner", Value::Null, owner),
        ]
    );
}

#[test]
fn limits_and_bad_arguments() {
    // A `hud` that hears nothing: 256 changes would fill the output it prints to.
    let fixture = Fixture::new(GARAGE, "");
    let mut host = fixture.host();
    let told = run(&mut host, "limit");
    // At most 256 keys: one more is refused; changing or clearing one that is there is not, and
    // then there is room again.
    assert_eq!(
        told[0],
        vec![
            json!("limit"),
            json!("limit"),
            json!("ok"),
            json!("ok"),
            json!("ok")
        ]
    );
    assert_eq!(
        run(&mut host, "bad"),
        vec![vec![
            json!("bad"),
            json!(false),
            json!(false),
            json!(false),
            json!(false),
            json!(false)
        ]]
    );
}

#[test]
fn data_stays_when_its_resource_stops_reads_in_on_removed_then_is_gone() {
    let fixture = Fixture::new(GARAGE, HUD);
    let mut host = fixture.host();
    let car = run(&mut host, "make")[0][1].as_u64().unwrap();
    run(&mut host, "set");
    // The resource that set it stops: the data stays (the car lives for ever).
    host.console("stop garage").unwrap();
    host.outgoing();
    let read = run(&mut host, "read");
    assert_eq!(read[0][2], json!(0.5));

    // Removed: Entity.OnRemoved still reads it, and nothing is heard of the drop.
    fixture.remove(&mut host, car);
    host.outgoing();
    let removed = crate::resources::tests::seen(&mut host);
    assert_eq!(removed.len(), 1, "{removed:?}");
    assert_eq!(removed[0][0], json!("removed"));
    assert_eq!(removed[0][1], json!(0.5));
    assert_eq!(removed[0][2]["fuel"], json!(0.5));

    // After it, the object finds nothing and changes nothing.
    assert_eq!(
        run(&mut host, "gone"),
        vec![vec![
            json!("gone"),
            json!("gone"),
            json!("gone"),
            json!("gone"),
            Value::Null,
            json!(true)
        ]]
    );
}
