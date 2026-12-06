use std::{path::PathBuf, sync::Arc, thread, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use darner_session::{Connection, Error, Mode, Role, resource::Event};
use serde_json::json;
use crate::{Server, ServerOptions, MissionTable, accounts::Store, auth::Auth};
use super::tests::Fixture;

fn peer(server:&Server)->thread::JoinHandle<Result<(),Error>>{
    let listener=server.listener.try_clone().unwrap();let shared=Arc::clone(&server.shared);
    thread::spawn(move||{let (socket,_)=listener.accept().unwrap();shared.serve(socket)})
}
fn command(client:&mut Connection,line:&str){
    client.send_event(&Event::new("dar:chatCommand",vec![json!(line)]).unwrap()).unwrap();
}
fn feedback(client:&mut Connection,expected:&str){
    let deadline=Instant::now()+Duration::from_secs(3);
    while Instant::now()<deadline{
        if client.snapshot().unwrap().events.iter().any(|event|event.name=="dar:chatLine"&&event.args.first().and_then(|line|line.get("text")).and_then(|text|text.as_str()).is_some_and(|text|text.contains(expected))){return;}
    }
    panic!("missing moderation feedback: {expected}");
}
fn setup()->(Fixture,Server,[(u64,String);2]){
    let fixture=Fixture::new();let store=Store::open(&fixture.0.join("accounts.redb"),crate::names::Rules::default()).unwrap();
    let now=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let profiles=[store.register_login("owner_one","hash",now).unwrap().unwrap(),store.register_login("player_one","hash",now).unwrap().unwrap()];
    let key=store.ticket_key().unwrap();let accounts=profiles.map(|profile|(profile.id,key.issue(profile.id,now+600)));
    let root=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/dar_core");let core=fixture.0.join("dar_core");std::fs::create_dir(&core).unwrap();
    for file in std::fs::read_dir(root).unwrap(){let file=file.unwrap();std::fs::copy(file.path(),core.join(file.file_name())).unwrap();}
    let config=core.join("config.lua");let mut text=std::fs::read_to_string(&config).unwrap();text.push_str(&format!("\nConfig.Admins={{'leonida:{}'}}\n",accounts[0].0));std::fs::write(config,text).unwrap();
    let server=Server::bind_accounts(ServerOptions{listen:"127.0.0.1:0".parse().unwrap(),mode:Mode::Story,capacity:2,host_key:String::new(),guest_key:String::new(),missions:MissionTable::default()},&[]).unwrap();
    server.set_accounts(Auth::local_accounts(store).unwrap());
    server.set_resource_list(fixture.0.clone(),fixture.0.join("framework.sqlite"),Some(vec!["dar_core".into()])).unwrap();
    (fixture,server,accounts)
}
fn join(server:&Server,account:&(u64,String),role:Role)->(Connection,thread::JoinHandle<Result<(),Error>>){
    let lease=server.shared.launchers.issue(role,Some(account.0)).unwrap();let worker=peer(server);
    let client=Connection::join_with_launcher(server.local_addr().unwrap(),role,"unused","",Some(&account.1),Some(&lease)).unwrap();
    (client,worker)
}

#[test]
fn authenticated_admin_ban_disconnects_tcp_and_blocks_old_tickets_until_unban(){
    // Given real account tickets, live launcher leases and the configured account administrator.
    let (_fixture,server,accounts)=setup();let (mut owner,owner_worker)=join(&server,&accounts[0],Role::Host);let (mut player,player_worker)=join(&server,&accounts[1],Role::Guest);
    let target=player.player_id.get();
    // When the administrator bans the player through the ordinary chat command wire.
    command(&mut owner,&format!("/ban {target} Repeated disruption"));feedback(&mut owner,"was banned");
    // Then the active connection receives the ban error and the old signed ticket cannot rejoin.
    assert!(matches!(player.snapshot(),Err(Error::Banned)));assert!(player_worker.join().unwrap().is_ok());
    let old_lease=server.shared.launchers.issue(Role::Guest,Some(accounts[1].0)).unwrap();let refused=peer(&server);
    assert!(matches!(Connection::join_with_launcher(server.local_addr().unwrap(),Role::Guest,"unused","",Some(&accounts[1].1),Some(&old_lease)),Err(Error::Banned)));
    assert!(refused.join().unwrap().is_ok());
    assert!(server.shared.accounts.get().unwrap().store().is_banned(accounts[1].0).unwrap());
    // Explicit undo is also authenticated and permits a fresh lease, never the removed seat.
    command(&mut owner,&format!("/unban {}",accounts[1].0));feedback(&mut owner,"was unbanned");
    let (replacement,replacement_worker)=join(&server,&accounts[1],Role::Guest);assert_ne!(replacement.player_id.get(),target);
    drop(replacement);assert!(replacement_worker.join().unwrap().is_err());drop(owner);assert!(owner_worker.join().unwrap().is_err());
    server.shared.resources.get().unwrap().stop_for_test();
}

#[test]
fn ordinary_account_cannot_kick_but_admin_kick_does_not_ban_the_account(){
    // Given an authenticated administrator and an ordinary account on real TCP sessions.
    let (_fixture,server,accounts)=setup();let (mut owner,owner_worker)=join(&server,&accounts[0],Role::Host);let (mut player,player_worker)=join(&server,&accounts[1],Role::Guest);
    // When the ordinary player forges a privileged command.
    command(&mut player,&format!("/kick {} Forged administrator",owner.player_id.get()));feedback(&mut player,"not permitted");
    // Then both players stay connected until the real administrator issues the removal.
    assert_eq!(owner.snapshot().unwrap().players.len(),2);
    command(&mut owner,&format!("/kick {} Test removal",player.player_id.get()));feedback(&mut owner,"was kicked");
    assert!(matches!(player.snapshot(),Err(Error::Kicked)));assert!(player_worker.join().unwrap().is_ok());
    assert!(!server.shared.accounts.get().unwrap().store().is_banned(accounts[1].0).unwrap());
    let (replacement,replacement_worker)=join(&server,&accounts[1],Role::Guest);drop(replacement);assert!(replacement_worker.join().unwrap().is_err());drop(owner);assert!(owner_worker.join().unwrap().is_err());
    server.shared.resources.get().unwrap().stop_for_test();
}

#[test]
fn stale_target_generation_cannot_remove_a_resumed_player(){
    // Given a command bound to the target's previous connection generation.
    let (_fixture,server,accounts)=setup();let lease=server.shared.launchers.issue(Role::Host,Some(accounts[0].0)).unwrap();
    let (owner,_)=server.shared.join(&format!("JOIN 10 host unused - {} {lease}",accounts[0].1)).unwrap();
    let lease=server.shared.launchers.issue(Role::Guest,Some(accounts[1].0)).unwrap();let (player,_)=server.shared.join(&format!("JOIN 10 guest unused - {} {lease}",accounts[1].1)).unwrap();
    let connections=std::collections::BTreeMap::from([(owner.id.get(),owner.connection),(player.id.get(),player.connection)]);
    let command=crate::moderation::parse(&format!("/ban {} Stale request",player.id),owner.id.get(),&connections).unwrap().unwrap();
    server.shared.lobby.lock().unwrap().seats.get_mut(&player.id).unwrap().connection+=1;
    // When the delayed command is applied after that generation changed.
    let result=server.shared.moderate(command);
    // Then neither the new connection nor its account is removed or banned.
    assert!(result.is_err());assert!(server.shared.lobby.lock().unwrap().seats.contains_key(&player.id));
    assert!(!server.shared.accounts.get().unwrap().store().is_banned(accounts[1].0).unwrap());
    drop(player);drop(owner);server.shared.resources.get().unwrap().stop_for_test();
}
