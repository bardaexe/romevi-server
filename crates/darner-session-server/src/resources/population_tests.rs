use super::{host::Host,tests::Fixture};
use crate::{Server,ServerOptions,MissionTable};
use darner_session::{Mode,resource::{self,cache::CachedResource}};
use std::{path::PathBuf,sync::Arc};

fn setup()->(Fixture,Server,Host){
    setup_with_enabled(None)
}
fn setup_with_enabled(enabled: Option<bool>)->(Fixture,Server,Host){
    let f=Fixture::new();let root=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources");
    for name in ["dar_core","dar_population"]{
        std::fs::create_dir(f.0.join(name)).unwrap();
        for entry in std::fs::read_dir(root.join(name)).unwrap(){let entry=entry.unwrap();if entry.path().extension().is_some_and(|ext|ext=="lua"){std::fs::copy(entry.path(),f.0.join(name).join(entry.file_name())).unwrap();}}
    }
    let mut config = String::from(r#"
        local slots={{position={0.0,0.0,3.0},heading=0.0},{position={10.0,0.0,3.0},heading=0.5}}
        Population={Pedestrians={count=2,models={'10960347306310371564'},slots=slots},
          Traffic={count=1,models={'1721641515765811298'},driverModels={'10960347306310371564'},slots=slots},
          ParkedCars={count=1,models={'9348849574835162371'},slots=slots},
          Presets={off={pedestrians=0,traffic=0,parked=0},
            normal={pedestrians=6,traffic=4,parked=2}}}
    "#);
    if let Some(enabled) = enabled {
        config.push_str(&format!("\nPopulation.Enabled={enabled}; Population.Preset='normal'"));
    }
    std::fs::write(f.0.join("dar_population/config.lua"), config).unwrap();
    let server=Server::bind(ServerOptions{listen:"127.0.0.1:0".parse().unwrap(),mode:Mode::FreeRoam,capacity:2,host_key:String::new(),guest_key:String::new(),missions:MissionTable::default()}).unwrap();
    server.set_world(&f.0.join("world.sqlite"),None).unwrap();
    let mut h=Host::with_world(f.0.clone(),f.0.join("scripts.sqlite"),Mode::FreeRoam,Some(vec!["dar_population".into()]),Some(Arc::downgrade(&server.shared))).unwrap();h.outgoing();
    (f,server,h)
}
fn rows(f:&Fixture)->Vec<(i64,String,String)>{
    let db=rusqlite::Connection::open(f.0.join("world.sqlite")).unwrap();
    let mut query=db.prepare("SELECT id,spawn_key,data FROM world_entities ORDER BY id").unwrap();
    query.query_map([],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap()
}
#[test]
fn lua_population_counts_are_live_scoped_and_preserve_full_model_hashes(){
    // Given real Lua resources publishing pedestrians, cars and drivers to SQLite.
    let (f,server,mut h)=setup();let before=rows(&f);assert_eq!(before.len(),4);
    let pedestrian=before.iter().find(|row|row.1.ends_with("pedestrians_1")).unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&pedestrian.2).unwrap()["model"].as_u64(),Some(10960347306310371564));
    let files=std::collections::BTreeMap::from([("fxmanifest.lua".into(),b"server_script 'server.lua'".to_vec()),("server.lua".into(),br#"SetWorldPopulation({{key='car',kind='vehicle',task='parked',model='1',pose={position={0.0,0.0,3.0},heading=0.0,velocity={0.0,0.0,0.0}}}})"#.to_vec())]);
    h.runtime.start(&CachedResource{info:resource::ResourceInfo{name:"other_resource".into(),version_hash:resource::cache::version_hash(&files)},files},None).unwrap();
    // When the console changes each count, retaining unchanged slots.
    h.console("population traffic 2").unwrap();h.console("population pedestrians 1").unwrap();h.outgoing();
    let after=rows(&f);assert_eq!(after.iter().filter(|row|row.1.starts_with("lua/dar_population/")).count(),4);
    assert!(after.iter().any(|row|row.0==pedestrian.0));
    // Then stopping the resource removes its entities without touching another owner.
    h.console("stop dar_population").unwrap();
    let remaining=rows(&f);assert_eq!(remaining.len(),1);assert_eq!(remaining[0].1,"lua/other_resource/car");
    drop(h);drop(server);
}
#[test]
fn invalid_count_or_database_failure_cannot_partially_replace_population(){
    // Given a populated world and a database failure on the second traffic slot.
    let (f,_server,mut h)=setup();let before=rows(&f);
    let db=rusqlite::Connection::open(f.0.join("world.sqlite")).unwrap();
    db.execute_batch("CREATE TRIGGER population_fail BEFORE INSERT ON world_entities WHEN NEW.spawn_key='lua/dar_population/traffic_2' BEGIN SELECT RAISE(ABORT,'injected failure'); END;").unwrap();
    // When admin changes fail validation or fail during the real SQLite commit.
    h.console("population pedestrians 3").unwrap();h.console("population traffic 2").unwrap();
    // Then persistent rows and the in-memory publication remain unchanged.
    assert_eq!(rows(&f),before);
    db.execute_batch("DROP TRIGGER population_fail").unwrap();h.console("population traffic 2").unwrap();
    assert_eq!(rows(&f).len(),5);
}
#[test]
fn remote_event_cannot_mint_population_and_unprivileged_commands_are_refused(){
    // Given one ordinary connected script player and the server-owned catalog.
    let (f,_server,mut h)=setup();h.players(vec![super::tests::player(7)]);let before=rows(&f);
    // When it tries both a made-up spawn event and the restricted command.
    let event=darner_session::resource::Event::new("SetWorldPopulation",vec![serde_json::json!([])]).unwrap();
    h.frame(7,&event.request().unwrap()).unwrap();h.outgoing();
    assert!(h.runtime.command(7,"population traffic 0",false).is_err());
    // Then only trusted server code can alter the catalog.
    assert_eq!(rows(&f),before);
}

#[test]
fn population_presets_scale_shared_counts_and_bound_them_by_measured_slots() {
    let (fixture, _server, mut host) = setup();
    let before = rows(&fixture);
    let pedestrian_id = before.iter().find(|row| row.1.ends_with("pedestrians_1")).unwrap().0;
    host.console("population preset normal").unwrap();
    let normal = rows(&fixture);
    assert_eq!(normal.len(), 6, "targets clamp to two measured slots per group");
    assert!(normal.iter().any(|row| row.0 == pedestrian_id));
    host.console("population density 0.25").unwrap();
    assert_eq!(rows(&fixture).len(), 2);
    let reduced = rows(&fixture);
    for command in ["population density -1", "population density 3", "population density nan", "population preset unknown"] {
        host.console(command).unwrap();
        assert_eq!(rows(&fixture), reduced, "invalid command changed persistent population: {command}");
    }
    host.console("population preset off").unwrap();
    assert!(rows(&fixture).is_empty());
}

#[test]
fn disabled_population_needs_an_admin_command_and_failed_preset_keeps_command_state() {
    let (fixture, _server, _host) = setup_with_enabled(Some(true));
    assert_eq!(rows(&fixture).len(), 6, "enabled startup applies the configured preset");
    let (fixture, _server, mut host) = setup_with_enabled(Some(false));
    assert!(rows(&fixture).is_empty());
    host.console("population preset normal").unwrap();
    assert_eq!(rows(&fixture).len(), 6);

    let (fixture, _server, mut host) = setup();
    let before = rows(&fixture);
    let database = rusqlite::Connection::open(fixture.0.join("world.sqlite")).unwrap();
    database.execute_batch("CREATE TRIGGER population_fail BEFORE INSERT ON world_entities WHEN NEW.spawn_key='lua/dar_population/traffic_2' BEGIN SELECT RAISE(ABORT,'injected failure'); END;").unwrap();
    host.console("population preset normal").unwrap();
    assert_eq!(rows(&fixture), before);
    database.execute_batch("DROP TRIGGER population_fail").unwrap();
    host.console("population density 0").unwrap();
    assert_eq!(rows(&fixture), before, "failed preset must preserve custom command state");
    host.console("population preset normal").unwrap();
    assert_eq!(rows(&fixture).len(), 6);
}
