use super::{host::Host,tests::{Fixture,player}};
use darner_session::{Mode,resource::Event};
use serde_json::{Value,json};
use std::{path::PathBuf,time::Duration};

fn host()->(Fixture,Host){
    let fixture=Fixture::new();let root=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources");
    for name in ["dar_core","dar_chat"]{
        let destination=fixture.0.join(name);std::fs::create_dir(&destination).unwrap();
        for file in std::fs::read_dir(root.join(name)).unwrap(){let file=file.unwrap();std::fs::copy(file.path(),destination.join(file.file_name())).unwrap();}
    }
    let config=fixture.0.join("dar_core/config.lua");let mut text=std::fs::read_to_string(&config).unwrap();text.push_str("\nConfig.Admins={'discord:1'}\n");std::fs::write(config,text).unwrap();
    let mut host=Host::with_starts(fixture.0.clone(),fixture.0.join("chat.sqlite"),Mode::FreeRoam,Some(vec!["dar_chat".into()])).unwrap();
    let mut players=vec![player(1),player(2),player(3),player(4)];players[0].name="account_handle".into();players[1].coords=Some([20.0,0.0,10.0]);players[2].coords=Some([100.0,0.0,10.0]);
    host.players(players);
    (fixture,host)
}
fn send(host:&mut Host,id:u64,event:&str,args:Vec<Value>){host.frame(id,&Event::new(event,args).unwrap().request().unwrap()).unwrap();host.outgoing();}
fn select(host:&mut Host,id:u64,last:&str){
    send(host,id,"dar:request",vec![json!(1),json!("character:create"),json!([1,{"firstName":"Alex","lastName":last,"dateOfBirth":"2000-01-01","appearance":{"model":"jason","components":{}}}])]);
    // Server lifecycle event represents completed native entry for this Lua routing test.
    host.runtime.lifecycle(&Event::new("dar:nativeEntered",vec![]).unwrap(),id);
    host.outgoing();for queue in host.queues.values_mut(){queue.clear();}
}
fn lines(host:&mut Host,id:u64)->Vec<Value>{host.queues.get_mut(&id).unwrap().drain(..).filter(|e|e.name=="dar:chatLine").map(|e|e.args[0].clone()).collect()}

#[test]
fn roleplay_proximity_uses_selected_character_and_excludes_far_or_unselected_players(){
    // Given selected characters at near and far accepted server positions.
    let (_fixture,mut host)=host();select(&mut host,1,"Owner");select(&mut host,2,"Near");select(&mut host,3,"Far");
    // When the sender includes a forged account-name argument.
    send(&mut host,1,"dar:chatSend",vec![json!("Hello nearby"),json!("spoofed")]);
    // Then only nearby active characters receive the server-owned character identity.
    let own=lines(&mut host,1);assert_eq!(own.len(),1);assert_eq!(own[0]["author"],"Alex Owner");assert_eq!(own[0]["channel"],"proximity");
    assert_eq!(lines(&mut host,2),own);assert!(lines(&mut host,3).is_empty());assert!(lines(&mut host,4).is_empty());assert!(host.runtime.errors.is_empty());
}
#[test]
fn uppercase_y_is_out_of_character_and_still_uses_character_identity(){
    // Given ready characters outside proximity range.
    let (_fixture,mut host)=host();select(&mut host,1,"Owner");select(&mut host,3,"Far");
    // When /Y is sent over the authenticated command route.
    send(&mut host,1,"dar:chatCommand",vec![json!("/Y Hello everyone")]);
    // Then distant active players receive OOC, with the selected character name.
    let distant=lines(&mut host,3);assert_eq!(distant.len(),1);assert_eq!(distant[0]["channel"],"ooc");assert_eq!(distant[0]["author"],"Alex Owner");assert_eq!(distant[0]["text"],"Hello everyone");assert!(lines(&mut host,4).is_empty());
}
#[test]
fn admin_channel_and_rate_limit_are_enforced_by_server_identity(){
    // Given one configured administrator and one ordinary active player.
    let (_fixture,mut host)=host();select(&mut host,1,"Owner");select(&mut host,2,"Near");
    // When admin chat is sent, followed by an immediate second message.
    send(&mut host,1,"dar:chatCommand",vec![json!("/a Staff message")]);
    assert_eq!(lines(&mut host,1)[0]["channel"],"admin");assert!(lines(&mut host,2).is_empty());
    send(&mut host,1,"dar:chatSend",vec![json!("Too fast")]);assert!(lines(&mut host,1).is_empty());
    host.runtime.tick(Duration::from_secs(2),Duration::from_secs(1));host.outgoing();
    send(&mut host,2,"dar:chatCommand",vec![json!("/a Forged staff")]);
    // Then ordinary players cannot broadcast an admin line, and spam was dropped.
    assert!(lines(&mut host,1).is_empty());assert!(lines(&mut host,2).iter().all(|line|line.get("channel")!=Some(&json!("admin"))));
}
