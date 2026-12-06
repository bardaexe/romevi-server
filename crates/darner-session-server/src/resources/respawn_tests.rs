use super::{host::Host, tests::{Fixture, player}};
use darner_session::{Mode, resource::{self, Event, cache::CachedResource}};
use serde_json::json;
use std::{collections::BTreeMap, path::PathBuf};

fn core_fixture() -> Fixture {
    let fixture = Fixture::new();
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/dar_core");
    let target = fixture.0.join("dar_core");
    std::fs::create_dir(&target).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        if entry.path().extension().is_some_and(|ext| ext == "lua") {
            std::fs::copy(entry.path(), target.join(entry.file_name())).unwrap();
        }
    }
    use std::io::Write;
    let mut config = std::fs::OpenOptions::new().append(true).open(target.join("config.lua")).unwrap();
    writeln!(config, "\nConfig.RoleplaySpawn={{position={{100,200,10}},heading=0}}").unwrap();
    fixture
}

fn probe(host: &mut Host, name: &str, source: &str) {
    let files = BTreeMap::from([
        ("fxmanifest.lua".into(), b"server_script 'probe.lua'".to_vec()),
        ("probe.lua".into(), source.as_bytes().to_vec()),
    ]);
    let bundle = CachedResource {
        info: resource::ResourceInfo { name: name.into(), version_hash: resource::cache::version_hash(&files) },
        files,
    };
    host.runtime.start(&bundle, None).unwrap();
}

fn select_entered(host: &mut Host) -> Event {
    let create = Event::new("dar:request", vec![json!(1), json!("character:create"), json!([1, {
        "firstName":"Alex", "lastName":"River", "dateOfBirth":"2000-01-01",
        "appearance":{"model":"lucia","components":{}}
    }])]).unwrap();
    host.frame(1, &create.request().unwrap()).unwrap();
    host.outgoing();
    let selected = host.queues.get_mut(&1).unwrap().drain(..).find(|event| event.name == "dar:characterSelected").unwrap();
    host.runtime.lifecycle(&Event::new("dar:nativeEntered", vec![]).unwrap(), 1);
    selected
}

#[test]
fn respawn_reenters_the_same_character_without_resetting_its_record() {
    // Given a selected, natively entered server character with a persistent balance.
    let fixture = core_fixture();
    let database = fixture.0.join("framework.sqlite");
    let mut host = Host::with_starts(fixture.0.clone(), database.clone(), Mode::FreeRoam, Some(vec!["dar_core".into()])).unwrap();
    host.players(vec![player(1)]);
    let original = select_entered(&mut host);
    let db = rusqlite::Connection::open(database).unwrap();
    let before: String = db.query_row("SELECT data FROM dar_players", [], |row| row.get(0)).unwrap();

    // When a trusted server resource requests respawn of that character.
    probe(&mut host, "respawn_probe", "local core=exports.dar_core:getSharedObject(); assert(core.RespawnPlayer(1))");
    host.outgoing();

    // Then entry uses a new nonce and the server spawn, keeping the same saved profile.
    let next = host.queues.get_mut(&1).unwrap().drain(..).find(|event| event.name == "dar:characterSelected").unwrap();
    assert_eq!(next.args[0], original.args[0]);
    assert_ne!(next.args[1]["selection"], original.args[1]["selection"]);
    assert_eq!(next.args[1]["spawn"]["position"], json!([100,200,10]));
    let after: String = db.query_row("SELECT data FROM dar_players", [], |row| row.get(0)).unwrap();
    assert_eq!(after, before);
    probe(&mut host, "respawn_not_entered", "local core=exports.dar_core:getSharedObject(); assert(core.RespawnPlayer(1)==false); assert(core.RespawnPlayer(999)==false)");
    assert!(host.runtime.errors.is_empty());
}

#[test]
fn death_resource_waits_then_reenters_once_without_trusting_a_client_request() {
    // Given a server-observed death and the actual server-only respawn resource.
    let fixture = core_fixture();
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/dar_respawn");
    let target = fixture.0.join("dar_respawn");
    std::fs::create_dir(&target).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        if entry.path().extension().is_some_and(|ext| ext == "lua") {
            std::fs::copy(entry.path(), target.join(entry.file_name())).unwrap();
        }
    }
    let mut host = Host::with_starts(fixture.0.clone(), fixture.0.join("framework.sqlite"), Mode::FreeRoam, Some(vec!["dar_respawn".into()])).unwrap();
    let mut member = player(1);
    member.dead = Some(true);
    host.players(vec![member.clone()]);
    select_entered(&mut host);
    host.runtime.tick(std::time::Duration::ZERO, std::time::Duration::from_secs(1));
    host.outgoing();

    // When the resource clock reaches its configured five-second death delay.
    host.runtime.tick(std::time::Duration::from_millis(4999), std::time::Duration::from_secs(1));
    host.outgoing();
    assert!(host.queues.get(&1).unwrap().is_empty());
    host.runtime.tick(std::time::Duration::from_millis(5500), std::time::Duration::from_secs(1));
    host.outgoing();

    // Then one fresh grant is issued, and further dead samples cannot flood entry.
    let events = host.queues.get_mut(&1).unwrap().drain(..).collect::<Vec<_>>();
    assert_eq!(events.iter().filter(|event|event.name=="dar:characterSelected").count(), 1);
    host.runtime.tick(std::time::Duration::from_secs(20), std::time::Duration::from_secs(1));
    host.outgoing();
    assert!(host.queues.get(&1).unwrap().is_empty());
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    let manifest = &host.bundles.iter().find(|bundle|bundle.client.info.name=="dar_respawn").unwrap().client.files;
    assert!(!manifest.contains_key("server.lua"));
    assert!(!manifest.contains_key("config.lua"));
}
