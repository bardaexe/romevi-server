use super::{host::Host, storage};
use std::{path::PathBuf, sync::atomic::{AtomicU64, Ordering}, time::Duration};
use romevi_script::{Runtime, Side, ScriptPlayer};
use romevi_session::{Error, resource::{self, Event}};

static NEXT: AtomicU64 = AtomicU64::new(1);
pub(super) struct Fixture(pub(super) PathBuf);
impl Fixture {
    pub(super) fn new() -> Self {
        let path = std::env::temp_dir().join(format!("romevi-resources-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&path).unwrap(); Self(path)
    }
    fn resource(&self, name: &str, manifest: &str, server: &str) {
        let root = self.0.join(name);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("fxmanifest.lua"), manifest).unwrap();
        std::fs::write(root.join("server.lua"), server).unwrap();
        std::fs::write(root.join("client.lua"), b"RegisterNetEvent('pong',function() end)").unwrap();
    }
    fn host(&self, starts: &[&str]) -> Host { Host::with_starts(self.0.clone(), self.0.join("framework.sqlite"), romevi_session::Mode::Story, starts.iter().map(|s| (*s).into()).collect()).unwrap() }
}
impl Drop for Fixture {
    fn drop(&mut self) { if let Err(error) = std::fs::remove_dir_all(&self.0) { eprintln!("fixture cleanup: {error}"); } }
}
pub(super) fn player(id: u64) -> ScriptPlayer {
    ScriptPlayer { id, name: format!("p{id}"), identifier: Some(format!("discord:{id}")), coords: Some([0.0,0.0,10.0]), dead: Some(false) }
}

#[test]
fn resources_obey_dependency_order_cycles_and_server_file_privacy() {
    let fixture = Fixture::new();
    fixture.resource("base", "server_script 'server.lua'; client_script 'client.lua'", "exports('ready',function() return true end)");
    fixture.resource("consumer", "dependency 'base'; server_script 'server.lua'", "assert(exports.base:ready())");
    let mut host = fixture.host(&["consumer"]);
    assert_eq!(host.bundles.iter().map(|b| b.client.info.name.as_str()).collect::<Vec<_>>(), ["base","consumer"]);
    let files = host.frame(1,"FILES base").unwrap();
    assert!(files.contains("client.lua:")); assert!(!files.contains("server.lua:"));
    assert!(matches!(host.frame(1,"FETCH base server.lua 0"),Err(Error::Resource)));
    assert!(host.console("stop base").is_err());
    host.console("restart consumer").unwrap();
    fixture.resource("base", "dependency 'consumer'; server_script 'server.lua'", "");
    assert!(Host::with_starts(fixture.0.clone(), fixture.0.join("other.sqlite"), romevi_session::Mode::Story, vec!["consumer".into()]).is_err());
}

#[test]
fn cfg_start_list_controls_loaded_resources_and_refresh_preserves_it(){
    let fixture=Fixture::new();fixture.resource("base","server_script 'server.lua'","exports('ready',function() return true end)");
    fixture.resource("consumer","dependency 'base'; server_script 'server.lua'","assert(exports.base:ready())");
    fixture.resource("unused","server_script 'server.lua'","error('must not start')");
    // The config's start list is authoritative: unlisted resources never start.
    let mut host=Host::with_starts(fixture.0.clone(),fixture.0.join("framework.sqlite"),romevi_session::Mode::Story,vec!["consumer".into()]).unwrap();
    assert_eq!(host.runtime.names(),["base","consumer"]);
    host.console("refresh").unwrap();assert_eq!(host.bundles.len(),2);assert!(host.runtime.errors.is_empty());
}

#[test]
fn events_are_rate_limited_queued_once_and_frame_bounded() {
    let fixture = Fixture::new();
    fixture.resource("chat", "server_script 'server.lua'", "RegisterNetEvent('ping', function(value) TriggerClientEvent('pong',source,value) end)");
    let mut host = fixture.host(&["chat"]); host.players(vec![player(1)]);
    let request = Event::new("ping",vec![serde_json::json!(42)]).unwrap().request().unwrap();
    for _ in 0..resource::MAX_EVENTS_PER_SECOND { assert_eq!(host.frame(1,&request).unwrap(),"OK"); }
    assert!(matches!(host.frame(1,&request),Err(Error::Rate)));
    host.outgoing();
    let first = host.append(1,"STATE free-roam 0 0 2".into()).unwrap();
    assert_eq!(first.matches(" ~").count(),resource::MAX_EVENTS_PER_STATE);
    assert_eq!(host.append(1,"STATE free-roam 0 0 2".into()).unwrap().matches(" ~").count(),4);
    assert_eq!(host.append(1,"STATE free-roam 0 0 2".into()).unwrap().matches(" ~").count(),0);
    let large = Event::new("large",vec![serde_json::json!("x".repeat(4000))]).unwrap();
    host.queues.get_mut(&1).unwrap().extend([large.clone(),large]);
    let frame = host.append(1,"STATE free-roam 0 0 2".into()).unwrap();
    assert!(frame.len() <= romevi_session::FRAME_LIMIT); assert_eq!(frame.matches(" ~").count(),1);
}

#[test]
fn sqlite_parameters_kvp_isolation_and_sandbox_restrictions() {
    let fixture = Fixture::new();
    let direct = storage::open(&fixture.0.join("direct.sqlite")).unwrap();
    assert!(direct.lock().unwrap().execute("ATTACH DATABASE ':memory:' AS other", []).is_err(), "direct connection authorizer must deny ATTACH");
    assert!(direct.lock().unwrap().execute("ATTACH DATABASE ? AS other", [":memory:"]).is_err(), "parameterized ATTACH must also be denied");
    fixture.resource("a", "server_script 'server.lua'", r#"
        assert(MySQL.scalar('SELECT value FROM resource_kvp WHERE key=?',{'missing'}) == nil)
        SetResourceKvp('state','saved')
        assert(GetResourceKvp('state')=='saved')
        MySQL.query('CREATE TABLE sample(id INTEGER PRIMARY KEY, label TEXT)',{})
        local id = MySQL.insert.await('INSERT INTO sample(label) VALUES (?)',{"quoted' value"})
        MySQL.query('SELECT label FROM sample WHERE id=?',{id},function(rows) assert(rows[1].label=="quoted' value") end)
        assert(not pcall(MySQL.query,'ATTACH DATABASE ? AS other',{':memory:'}))
        assert(not pcall(MySQL.query,'PRAGMA writable_schema=ON',{}))
        assert(not pcall(MySQL.transaction,{
            {query='INSERT INTO sample(label) VALUES (?)',values={'rolled back'}},
            {query='INSERT INTO missing_table VALUES (?)',values={1}}
        }))
        assert(MySQL.scalar('SELECT COUNT(*) FROM sample',{})==1)
    "#);
    fixture.resource("b", "server_script 'server.lua'", "assert(GetResourceKvp('state')==nil)");
    let host = fixture.host(&["a", "b"]);
    assert!(host.runtime.errors.is_empty());
    drop(host);
    let db = storage::open(&fixture.0.join("framework.sqlite")).unwrap();
    let mut runtime = Runtime::new(Side::Server); storage::install(&mut runtime, db, romevi_session::Mode::Story);
    let mut bundles = super::catalog::load_selected(&fixture.0, &["a".into(), "b".into()]).unwrap();
    let a = bundles.remove(0);
    let mut scripts = a.scripts;
    scripts.files.insert("server.lua".into(),b"assert(GetResourceKvp('state')=='saved')".to_vec());
    runtime.start(&scripts,None).unwrap();
}

#[test]
fn framework_economy_is_server_only_persistent_and_inventory_bounded() {
    let fixture = Fixture::new();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources");
    let mut host = Host::with_starts(root,fixture.0.join("framework.sqlite"), romevi_session::Mode::Story, ["dar_jobs","dar_housing","dar_admin","dar_chat","dar_respawn","dar_phone","dar_population"].map(String::from).to_vec()).unwrap();
    host.players(vec![player(1)]);
    host.console("givemoney 1 cash 100").unwrap();
    host.runtime.tick(Duration::ZERO,Duration::from_secs(1));
    let assertion = r#"
        local DAR=exports.dar_core:getSharedObject()
        local p=DAR.GetPlayerFromId(1)
        assert(p.getMoney()==600)
        assert(not p.addMoney(-5))
        assert(not p.removeMoney(999999))
        assert(p.addInventoryItem('water',2))
        assert(not p.addInventoryItem('water',1000))
        assert(not p.removeInventoryItem('water',3))
        assert(p.setJob('police',0))
        assert(not p.setJob('missing',0))
        assert(p.setDuty(true))
    "#;
    let files = std::collections::BTreeMap::from([
        ("fxmanifest.lua".into(),b"server_script 'server.lua'".to_vec()),
        ("server.lua".into(),assertion.as_bytes().to_vec()),
    ]);
    let bundle = resource::cache::CachedResource { info: resource::ResourceInfo { name:"assertion".into(),version_hash:resource::cache::version_hash(&files) },files };
    host.runtime.start(&bundle,None).unwrap();
    host.players(vec![]); host.players(vec![player(1)]);
    host.runtime.stop("assertion").unwrap();
    let mut bundle = bundle;
    bundle.files.insert("server.lua".into(),b"local p=exports.dar_core:getSharedObject().GetPlayerFromId(1); assert(p.getMoney()==600); assert(p.getInventoryItem('water').count==2); assert(p.getJob().name=='police')".to_vec());
    host.runtime.start(&bundle,None).unwrap();
    assert!(host.runtime.errors.is_empty());
}
