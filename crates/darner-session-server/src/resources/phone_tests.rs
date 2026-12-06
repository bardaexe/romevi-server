use super::{host::Host,tests::{Fixture,player}};
use darner_session::{Mode,resource::{self,Event,cache::CachedResource}};
use serde_json::{Value,json};
use std::{collections::BTreeMap,ops::{Deref,DerefMut},path::PathBuf,time::Duration};

struct TestHost{host:Host,now:Duration}
impl Deref for TestHost{type Target=Host;fn deref(&self)->&Host{&self.host}}
impl DerefMut for TestHost{fn deref_mut(&mut self)->&mut Host{&mut self.host}}

fn fixture()->Fixture{
    let fixture=Fixture::new();let root=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources");
    for name in ["dar_core","dar_phone"]{let destination=fixture.0.join(name);std::fs::create_dir(&destination).unwrap();for entry in std::fs::read_dir(root.join(name)).unwrap(){let entry=entry.unwrap();if entry.path().extension().is_some_and(|ext|ext=="lua"){std::fs::copy(entry.path(),destination.join(entry.file_name())).unwrap();}}}
    fixture
}
fn open(f:&Fixture)->TestHost{TestHost{host:Host::with_starts(f.0.clone(),f.0.join("phone.sqlite"),Mode::FreeRoam,Some(vec!["dar_phone".into()])).unwrap(),now:Duration::ZERO}}
fn dispatch(h:&mut TestHost,id:u64,name:&str,args:Vec<Value>)->Vec<Event>{h.frame(id,&Event::new(name,args).unwrap().request().unwrap()).unwrap();h.outgoing();assert!(h.runtime.errors.is_empty(),"{:?}",h.runtime.errors);h.queues.get_mut(&id).unwrap().drain(..).collect()}
fn event(h:&mut TestHost,id:u64,name:&str,args:Vec<Value>)->Vec<Event>{h.now=h.now.saturating_add(Duration::from_secs(1));let now=h.now;h.runtime.tick(now,Duration::from_secs(1));h.outgoing();dispatch(h,id,name,args)}
fn successful(reply:&[Value])->&Value{assert_eq!(reply[1],true,"phone response: {reply:?}");&reply[2]}
fn select(h:&mut TestHost,id:u64){
    create(h,id);
    h.runtime.lifecycle(&Event::new("dar:nativeEntered",vec![]).unwrap(),id);h.outgoing();
}
fn create(h:&mut TestHost,id:u64){
    let result=event(h,id,"dar:request",vec![json!(1),json!("character:create"),json!([1,{"firstName":"Alex","lastName":"River","dateOfBirth":"2000-01-01","appearance":{"model":"lucia","components":{}}}])]);assert_eq!(result.iter().find(|e|e.name=="dar:response").unwrap().args[1],true);
}
fn phone(h:&mut TestHost,id:u64,operation:&str,args:Value)->Vec<Value>{event(h,id,"dar:phoneRequest",vec![json!(7),json!(operation),args]).into_iter().find(|e|e.name=="dar:phoneResponse").unwrap().args}
fn probe(h:&mut TestHost,name:&str,source:&str){let files=BTreeMap::from([("fxmanifest.lua".into(),b"server_script 'probe.lua'".to_vec()),("probe.lua".into(),source.as_bytes().to_vec())]);let bundle=CachedResource{info:resource::ResourceInfo{name:name.into(),version_hash:resource::cache::version_hash(&files)},files};h.runtime.start(&bundle,None).unwrap();}

#[test]
fn contacts_and_offline_messages_persist_by_selected_character_and_fit_protocol(){
    // Given two registered phone numbers belonging to selected server characters.
    let f=fixture();let mut h=open(&f);h.players(vec![player(1),player(2),player(3)]);select(&mut h,1);select(&mut h,2);create(&mut h,3);
    let a=successful(&phone(&mut h,1,"get",json!({})))["number"].as_str().unwrap().to_owned();let b=successful(&phone(&mut h,2,"get",json!({})))["number"].as_str().unwrap().to_owned();assert_ne!(a,b);
    successful(&phone(&mut h,1,"contact",json!({"number":b,"name":"Friend"})));h.players(vec![player(1),player(3)]);
    // When the sender writes to that offline number and the host restarts.
    successful(&phone(&mut h,1,"message",json!({"number":b,"text":"Offline hello","owner":"forged"})));drop(h);
    let mut h=open(&f);h.players(vec![player(1),player(2),player(3)]);
    for id in [1,2]{let selected=event(&mut h,id,"dar:request",vec![json!(1),json!("character:select"),json!([1])]);assert_eq!(selected.iter().find(|e|e.name=="dar:response").unwrap().args[1],true);h.runtime.lifecycle(&Event::new("dar:nativeEntered",vec![]).unwrap(),id);}
    // Then saved contacts and mailboxes retain server identity, with private data excluded.
    let sender=phone(&mut h,1,"get",json!({}));assert_eq!(successful(&sender)["contacts"][0]["name"],"Friend");assert_eq!(sender[2]["number"],a);
    let recipient=phone(&mut h,2,"get",json!({}));assert_eq!(successful(&recipient)["messages"][0]["sender"],a);assert_eq!(recipient[2]["messages"][0]["body"],"Offline hello");assert!(recipient[2].get("identifier").is_none());assert!(Event::new("dar:phoneResponse",recipient).is_ok());
    assert_eq!(phone(&mut h,3,"get",json!({}))[1],false);
}

#[test]
fn fully_populated_pages_respect_the_real_event_byte_limit_with_escaped_text(){
    // Given worst-case escaped text across all visible contacts and messages.
    let f=fixture();let mut h=open(&f);h.players(vec![player(1)]);select(&mut h,1);let own=phone(&mut h,1,"get",json!({}))[2]["number"].clone();
    probe(&mut h,"phone_populate",r#"local p=exports.dar_core:getSharedObject().GetPlayerFromId(1);local owner=p.getIdentifier();for i=1,8 do MySQL.insert('INSERT INTO dar_phone_contacts(owner,number,name) VALUES (?,?,?)',{owner,('555-%06d'):format(i),string.rep('"',48)}) end;for i=1,4 do MySQL.insert('INSERT INTO dar_phone_messages(owner,sender,recipient,body) VALUES (?,?,?,?)',{owner,'555-000001','555-000001',string.rep('"',240)}) end"#);
    // When the real phone snapshot crosses the real Lua-to-network boundary.
    let result=phone(&mut h,1,"get",json!({}));
    // Then every row is delivered within 4096 bytes without leaking ownership.
    successful(&result);assert_eq!(result[2]["contacts"].as_array().unwrap().len(),8);assert_eq!(result[2]["messages"].as_array().unwrap().len(),4);assert_eq!(result[2]["number"],own);assert!(Event::new("dar:phoneResponse",result).is_ok());
}

#[test]
fn transfer_commits_both_database_balances_and_both_live_records_together(){
    // Given two ready characters with the initial server bank balance.
    let f=fixture();let mut h=open(&f);h.players(vec![player(1),player(2)]);select(&mut h,1);select(&mut h,2);let b=phone(&mut h,2,"get",json!({}))[2]["number"].clone();
    // When a transfer is made through the authenticated phone event.
    let reply=phone(&mut h,1,"transfer",json!({"number":b,"amount":125,"bank":999999}));successful(&reply);
    // Then both memory and persisted records reflect one conserved transfer.
    assert_eq!(reply[2]["bank"],2375);assert_eq!(successful(&phone(&mut h,2,"get",json!({})))["bank"],2625);
    probe(&mut h,"phone_transfer_check",r#"local D=exports.dar_core:getSharedObject();for id,balance in pairs({[1]=2375,[2]=2625}) do local p=D.GetPlayerFromId(id);assert(p.getAccount('bank').money==balance);assert(json.decode(MySQL.scalar('SELECT data FROM dar_players WHERE identifier=?',{p.getIdentifier()})).accounts.bank==balance) end"#);
}

#[test]
fn database_failure_rolls_back_debit_and_leaves_both_live_records_unchanged(){
    // Given a database trigger that rejects only the recipient's credit write.
    let f=fixture();let mut h=open(&f);h.players(vec![player(1),player(2)]);select(&mut h,1);select(&mut h,2);let b=phone(&mut h,2,"get",json!({}))[2]["number"].clone();
    probe(&mut h,"phone_trigger",r#"local p=exports.dar_core:getSharedObject().GetPlayerFromId(2);SetResourceKvp('recipient',p.getIdentifier());MySQL.query("CREATE TRIGGER reject_phone_credit BEFORE UPDATE ON dar_players WHEN NEW.identifier = '" .. p.getIdentifier():gsub("'","''") .. "' BEGIN SELECT RAISE(ABORT,'test credit failure'); END",{})"#);
    // When the second write fails inside the real two-record SQLite transaction.
    assert_eq!(phone(&mut h,1,"transfer",json!({"number":b,"amount":100}))[1],false);
    // Then no debit or credit survives in memory or on disk.
    probe(&mut h,"phone_rollback_check",r#"local D=exports.dar_core:getSharedObject();for id=1,2 do local p=D.GetPlayerFromId(id);assert(p.getAccount('bank').money==2500);assert(json.decode(MySQL.scalar('SELECT data FROM dar_players WHERE identifier=?',{p.getIdentifier()})).accounts.bank==2500) end"#);
}

#[test]
fn transfer_rejects_self_fractional_negative_excessive_and_unready_targets(){
    // Given two ready characters and one selected character that has not entered.
    let f=fixture();let mut h=open(&f);h.players(vec![player(1),player(2),player(3)]);select(&mut h,1);select(&mut h,2);create(&mut h,3);
    // When invalid amounts/targets reach the authoritative helper.
    probe(&mut h,"phone_invalid_transfers",r#"local D=exports.dar_core:getSharedObject();for _,amount in ipairs({0,-1,0.5,2501,1000000001}) do assert(not D.TransferBank(1,2,amount)) end;assert(not D.TransferBank(1,1,1));assert(not D.TransferBank(1,3,1));assert(not D.TransferBank(1,99,1));assert(D.GetPlayerFromId(1).getAccount('bank').money==2500 and D.GetPlayerFromId(2).getAccount('bank').money==2500)"#);
    // Then the phone source cannot forge ownership to access another mailbox.
    let bad=phone(&mut h,3,"get",json!({"source":1,"identifier":"forged"}));assert_eq!(bad[1],false);
}

#[test]
fn cooldown_rejects_an_immediate_repeat_and_expires_at_its_scheduler_deadline(){
    // Given a successful phone read at the fixture's current absolute time.
    let f=fixture();let mut h=open(&f);h.players(vec![player(1)]);select(&mut h,1);successful(&phone(&mut h,1,"get",json!({})));
    // When another request arrives without advancing the scheduler clock.
    let repeated=dispatch(&mut h,1,"dar:phoneRequest",vec![json!(8),json!("get"),json!({})]);let repeated=repeated.iter().find(|e|e.name=="dar:phoneResponse").unwrap();
    // Then the production cooldown refuses it, and its real timer later releases it.
    assert_eq!(repeated.args[1],false,"phone response: {:?}",repeated.args);
    h.now=h.now.saturating_add(Duration::from_millis(250));let now=h.now;h.runtime.tick(now,Duration::from_secs(1));h.outgoing();
    let resumed=dispatch(&mut h,1,"dar:phoneRequest",vec![json!(9),json!("get"),json!({})]);let resumed=resumed.iter().find(|e|e.name=="dar:phoneResponse").unwrap();successful(&resumed.args);
}
