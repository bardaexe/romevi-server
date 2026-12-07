use super::{host::Host, tests::{Fixture, player}};
use darner_session::{Mode, resource::Event};

fn character_host(root:std::path::PathBuf,database:std::path::PathBuf)->Host{
    // These persistence tests need the real character/admin Lua, but no live world.
    Host::with_starts(root,database,Mode::FreeRoam,Some(vec!["dar_admin".into()])).unwrap()
}

fn callback(host: &mut Host, id: u64, name: &str, args: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
    let event = Event::new("dar:request", vec![serde_json::json!(1), serde_json::json!(name), serde_json::Value::Array(args)]).unwrap();
    host.frame(id, &event.request().unwrap()).unwrap(); host.outgoing();
    host.queues.get_mut(&id).unwrap().drain(..).find(|e| e.name == "dar:response").expect("callback reply").args.into_iter().skip(1).collect()
}

#[test]
fn unavailable_jason_profiles_remain_saved_and_lucia_can_still_join(){
    use serde_json::json;
    // Given a saved profile from before the temporary Jason restriction.
    let fixture=Fixture::new();let root=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources");let database=fixture.0.join("restricted.sqlite");
    let mut host=character_host(root.clone(),database.clone());host.players(vec![player(1)]);
    let mut details=json!({"firstName":"Alex","lastName":"River","dateOfBirth":"2000-02-29","appearance":{"model":"lucia","components":{}}});
    assert_eq!(callback(&mut host,1,"character:create",vec![json!(1),details.clone()])[0],true);drop(host);
    let db=rusqlite::Connection::open(&database).unwrap();
    let original:String=db.query_row("SELECT data FROM dar_players",[],|row|row.get(0)).unwrap();let mut saved:serde_json::Value=serde_json::from_str(&original).unwrap();saved["appearance"]["model"]=json!("jason");
    let saved=saved.to_string();db.execute("UPDATE dar_players SET data=?",[&saved]).unwrap();
    details["appearance"]["model"]=json!("jason");let metadata=details.to_string();db.execute("UPDATE dar_characters SET metadata=?",[&metadata]).unwrap();
    let mut host=character_host(root,database);host.players(vec![player(1)]);
    // When an old or modified client attempts creation or selection.
    assert_eq!(callback(&mut host,1,"character:create",vec![json!(2),details.clone()])[0],false);
    assert_eq!(callback(&mut host,1,"character:select",vec![json!(1)])[0],false);
    let list=callback(&mut host,1,"character:list",vec![]);assert_eq!(list[1][0]["available"],false);
    // Then the original profile is untouched, and another Lucia slot can join.
    assert_eq!(db.query_row("SELECT data FROM dar_players",[],|row|row.get::<_,String>(0)).unwrap(),saved);
    assert_eq!(db.query_row("SELECT metadata FROM dar_characters",[],|row|row.get::<_,String>(0)).unwrap(),metadata);
    details["appearance"]["model"]=json!("lucia");assert_eq!(callback(&mut host,1,"character:create",vec![json!(2),details])[0],true);
    assert!(host.runtime.errors.is_empty(),"{:?}",host.runtime.errors);
}

#[test]
fn roleplay_slots_are_profile_owned_persisted_and_keep_separate_balances() {
    let fixture = Fixture::new();
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources");
    let mut host = character_host(root, fixture.0.join("roleplay.sqlite"));
    host.players(vec![player(1), player(2)]);
    let details = serde_json::json!({"firstName":"Alex","lastName":"Owner","dateOfBirth":"2000-02-29","appearance":{"model":"lucia","components":{"0":{"drawable":1,"texture":0}}}});
    assert_eq!(callback(&mut host,1,"character:list",vec![])[0],true);
    assert_eq!(callback(&mut host,1,"character:create",vec![serde_json::json!(4),details.clone()])[0],false);
    let created = callback(&mut host,1,"character:create",vec![serde_json::json!(1),details.clone()]);
    assert_eq!(created[0],true);
    assert_eq!(created[1]["name"],"Alex Owner");
    assert_eq!(created[1]["accounts"]["cash"],500);
    assert_eq!(callback(&mut host,1,"character:create",vec![serde_json::json!(1),details.clone()])[0],false);
    host.console("givemoney 1 cash 100").unwrap();
    assert_eq!(callback(&mut host,2,"character:select",vec![serde_json::json!(1)])[0],false);
    host.players(vec![player(2)]); host.players(vec![player(1),player(2)]);
    let selected = callback(&mut host,1,"character:select",vec![serde_json::json!(1)]);
    assert_eq!(selected[0],true);
    assert_eq!(selected[1]["accounts"]["cash"],600);
    assert_eq!(selected[1]["appearance"]["model"],"lucia");
    let listed=callback(&mut host,1,"character:list",vec![]);
    assert_eq!(listed[3],1);
    host.players(vec![player(2)]); host.players(vec![player(1),player(2)]);
    let second = callback(&mut host,1,"character:create",vec![serde_json::json!(2),details]);
    assert_eq!(second[0],true);
    assert_eq!(second[1]["accounts"]["cash"],500);
    assert!(host.runtime.errors.is_empty(),"{:?}",host.runtime.errors);
}

#[test]
fn native_ui_callbacks_are_isolated_and_remembered_slot_survives_server_restart(){
    let fixture=Fixture::new();
    let root=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources");
    let database=fixture.0.join("characters.sqlite");
    let mut host=character_host(root.clone(),database.clone());
    host.players(vec![player(1),player(2)]);
    let details=serde_json::json!({"firstName":"Alex","lastName":"River","dateOfBirth":"2000-02-29","appearance":{"model":"lucia","components":{}}});
    assert_eq!(callback(&mut host,1,"character:create",vec![serde_json::json!(2),details])[0],true);
    drop(host);
    let mut host=character_host(root,database);
    host.players(vec![player(1),player(2)]);
    for (id,name) in [(1,"character:list"),(2,"character:list"),(1,"dar:setDuty")] {
        let event=Event::new("dar:uiRequest",vec![serde_json::json!(7),serde_json::json!(name),serde_json::json!([])]).unwrap();
        host.frame(id,&event.request().unwrap()).unwrap();host.outgoing();
        let events=host.queues.get_mut(&id).unwrap().drain(..).collect::<Vec<_>>();
        assert!(!events.iter().any(|event|event.name=="dar:response"));
        let reply=&events.iter().find(|event|event.name=="dar:uiResponse").unwrap().args;
        assert_eq!(reply[0],7);
        if name=="dar:setDuty" {assert_eq!(reply[1],false);}
        else if id==1 {assert_eq!(reply[2][0]["slot"],2);assert_eq!(reply[4],2);}
        else {assert!(reply.get(4).is_none_or(serde_json::Value::is_null));}
    }
    assert!(host.runtime.errors.is_empty(),"{:?}",host.runtime.errors);
}

#[test]
fn profile_selection_requires_native_confirmation_and_resume_requires_a_fresh_nonce(){
    use darner_session::{Motion,Role,Transform};
    use serde_json::json;
    let fixture=Fixture::new();let source=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/dar_core");
    let resource=fixture.0.join("dar_core");std::fs::create_dir(&resource).unwrap();
    for file in std::fs::read_dir(source).unwrap(){let file=file.unwrap();std::fs::copy(file.path(),resource.join(file.file_name())).unwrap();}
    let config=resource.join("config.lua");let mut text=std::fs::read_to_string(&config).unwrap();text.push_str("\nConfig.RoleplaySpawn={position={100,200,10},heading=0.5}\n");std::fs::write(config,text).unwrap();
    let mut host=Host::with_starts(fixture.0.clone(),fixture.0.join("entry.sqlite"),Mode::FreeRoam,Some(vec!["dar_core".into()])).unwrap();
    let store=crate::accounts::Store::in_memory();let profile=store.register_login("native_player","hash",1).unwrap().unwrap();
    let expiry=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()+60;
    let ticket=store.ticket_key().unwrap().issue(profile.id,expiry);
    let server=crate::Server::bind_accounts(crate::ServerOptions{listen:"127.0.0.1:0".parse().unwrap(),mode:Mode::FreeRoam,capacity:2,host_key:String::new(),guest_key:String::new(),missions:crate::MissionTable::default()},&[]).unwrap();
    server.set_accounts(crate::auth::Auth::local_accounts(store).unwrap());
    let lease=server.shared.launchers.issue(Role::Guest,Some(profile.id)).unwrap();
    let (member,resume)=server.shared.join(&format!("JOIN 10 guest native_player - {ticket} {lease}")).unwrap();
    let id=member.id.get();host.players(vec![darner_script::ScriptPlayer{id,name:"native_player".into(),identifier:Some(format!("leonida:{}",profile.id)),coords:None,dead:None}]);host.connection(id,member.connection);
    server.shared.request(&member,"LOADED 0").unwrap();
    let create=Event::new("dar:request",vec![json!(1),json!("character:create"),json!([1,{"firstName":"Alex","lastName":"River","dateOfBirth":"2000-01-01","appearance":{"model":"lucia","components":{}}}])]).unwrap();
    host.frame(id,&create.request().unwrap()).unwrap();super::apply(&server.shared,&mut host);
    let selected=host.queues.get_mut(&id).unwrap().drain(..).find(|event|event.name=="dar:characterSelected").unwrap();
    let selection=selected.args[1]["selection"].clone();assert_eq!(selected.args[1]["spawn"]["position"],json!([100,200,10]));
    let mut sync="SYNC 0".to_owned();Motion{sequence:1,transform:Some(Transform::new([100.0,200.0,10.0],0.5).unwrap())}.write(' ',&mut sync).unwrap();
    server.shared.request(&member,&sync).unwrap();assert!(server.shared.lobby.lock().unwrap().players[&member.id].motion.is_none());
    let ack=Event::new("dar:characterNativeReady",vec![json!(1),selection.clone()]).unwrap();
    host.frame(id,&ack.request().unwrap()).unwrap();super::apply(&server.shared,&mut host);
    assert!(server.shared.lobby.lock().unwrap().seats[&member.id].character_ready);
    assert!(host.queues.get_mut(&id).unwrap().drain(..).any(|event|event.name=="dar:characterEntered"&&event.args==ack.args));
    let (replacement,_)=server.shared.resume(&format!("RESUME 10 {resume}")).unwrap();
    assert!(!server.shared.lobby.lock().unwrap().seats[&member.id].character_ready);
    host.connection(id,replacement.connection);super::apply(&server.shared,&mut host);
    assert!(host.frame(id,&ack.request().unwrap()).is_err());
    let choose=Event::new("dar:request",vec![json!(2),json!("character:select"),json!([1])]).unwrap();host.frame(id,&choose.request().unwrap()).unwrap();super::apply(&server.shared,&mut host);
    let selected=host.queues.get_mut(&id).unwrap().drain(..).find(|event|event.name=="dar:characterSelected").unwrap();
    assert_ne!(selected.args[1]["selection"],selection);
    let ack=Event::new("dar:characterNativeReady",vec![json!(1),selected.args[1]["selection"].clone()]).unwrap();
    host.frame(id,&ack.request().unwrap()).unwrap();super::apply(&server.shared,&mut host);assert!(!server.shared.lobby.lock().unwrap().seats[&member.id].character_ready);
    server.shared.request(&replacement,"LOADED 0").unwrap();host.frame(id,&ack.request().unwrap()).unwrap();super::apply(&server.shared,&mut host);
    assert!(server.shared.lobby.lock().unwrap().seats[&member.id].character_ready);
    assert!(server.shared.request(&member,&sync).is_err());
}
