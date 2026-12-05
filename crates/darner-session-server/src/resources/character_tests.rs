use super::{host::Host, tests::{Fixture, player}};
use darner_session::{Mode, resource::Event};

fn callback(host: &mut Host, id: u64, name: &str, args: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
    let event = Event::new("dar:request", vec![serde_json::json!(1), serde_json::json!(name), serde_json::Value::Array(args)]).unwrap();
    host.frame(id, &event.request().unwrap()).unwrap(); host.outgoing();
    host.queues.get_mut(&id).unwrap().drain(..).find(|e| e.name == "dar:response").expect("callback reply").args.into_iter().skip(1).collect()
}

#[test]
fn roleplay_slots_are_profile_owned_persisted_and_keep_separate_balances() {
    let fixture = Fixture::new();
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources");
    let mut host = Host::new(root, fixture.0.join("roleplay.sqlite"), Mode::FreeRoam).unwrap();
    host.players(vec![player(1), player(2)]);
    let details = serde_json::json!({"firstName":"Alex","lastName":"Owner","dateOfBirth":"2000-02-29","appearance":{"model":"jason","components":{"0":{"drawable":1,"texture":0}}}});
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
    assert_eq!(selected[1]["appearance"]["model"],"jason");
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
    let mut host=Host::new(root.clone(),database.clone(),Mode::FreeRoam).unwrap();
    host.players(vec![player(1),player(2)]);
    let details=serde_json::json!({"firstName":"Alex","lastName":"River","dateOfBirth":"2000-02-29","appearance":{"model":"lucia","components":{}}});
    assert_eq!(callback(&mut host,1,"character:create",vec![serde_json::json!(2),details])[0],true);
    drop(host);
    let mut host=Host::new(root,database,Mode::FreeRoam).unwrap();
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
