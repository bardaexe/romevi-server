//! Actual Lua/server-resource flow. The native boundary is an in-memory marker device.
use super::{host::Host,tests::{Fixture,player}};
use darner_script::{Game,Outbound,Runtime,Side};
use darner_session::resource::Event;
use serde_json::{Value,json};
use std::{collections::BTreeMap,path::PathBuf,sync::{Arc,Mutex},time::Duration};

#[derive(Default)]struct Markers(Mutex<(u64,BTreeMap<u64,String>)>);
impl Game for Markers {
    fn invoke(&self,_:u64,_:Vec<Value>)->Result<Vec<Value>,String>{Err("unsupported native".into())}
    fn invoke_for(&self,owner:&str,operation:u64,args:Vec<Value>)->Result<Vec<Value>,String>{
        use darner_script::native::*;
        let mut state=self.0.lock().unwrap();
        let answer=match operation {
            ADD_BLIP_FOR_COORD=>{state.0+=1;let token=state.0;state.1.insert(token,owner.into());json!(token)},
            DOES_BLIP_EXIST=>json!(state.1.get(&args[0].as_u64().unwrap()).is_some_and(|name|name==owner)),
            REMOVE_BLIP=>{state.1.remove(&args[0].as_u64().unwrap());json!(true)},
            SET_BLIP_SCALE=>json!(true),
            _=>return Err("unsupported native".into()),
        };
        Ok(vec![answer])
    }
    fn player_ped(&self)->u64{1}
    fn coords(&self,_:u64)->Result<[f32;3],String>{Ok([10.0,20.0,30.0])}
}

#[test]
fn smoke_resource_runs_lua_roundtrip_and_rejects_another_players_nonce(){
    // Given real server/client Lua resources, SQLite storage and two connected players.
    let fixture=Fixture::new();
    let root=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources");
    let mut host=Host::with_starts(root,fixture.0.join("framework.sqlite"),darner_session::Mode::Story,Some(vec!["sdk_smoketest".into()])).unwrap();
    host.players(vec![player(7),player(8)]);
    let markers=Arc::new(Markers::default());let mut client=Runtime::new(Side::Client);
    client.start(&host.bundles[0].client,Some(markers.clone())).unwrap();
    // When the authenticated player's console command starts the diagnostic.
    host.frame(7,&Event::new("dar:chatCommand",vec![json!("/sdktest")]).unwrap().request().unwrap()).unwrap();
    let mut report=None;let mut acknowledged=false;
    for step in 0..50 {
        let now=Duration::from_millis(step*100);
        host.runtime.tick(now,Duration::from_secs(1));host.outgoing();
        for event in host.queues.get_mut(&7).unwrap().drain(..){
            acknowledged|=event.name=="sdk_smoketest:smoke:ack";
            client.dispatch(&event,None);
        }
        client.tick(now,Duration::from_secs(1));
        for outbound in client.drain(){
            if let Outbound::Server(event)=outbound{
                if event.name=="sdk_smoketest:smoke:result"{
                    // The same report sent by another authenticated player cannot acknowledge.
                    host.frame(8,&event.request().unwrap()).unwrap();host.outgoing();
                    assert!(host.queues.get(&8).unwrap().is_empty());
                    report=Some(event.args[1].clone());
                }
                host.frame(7,&event.request().unwrap()).unwrap();
            }
        }
    }
    // Then the real Lua probes report values, while visibility remains manual.
    let report=report.expect("client produced a diagnostic report");
    for check in ["json","export","scheduler","player","blip_create","blip_scale","blip_remove","runtime"]{assert_eq!(report[check],"PASS","{check}");}
    assert_eq!(report["map_visibility"],"WAIT");assert!(acknowledged);
    assert!(client.errors.is_empty());assert!(host.runtime.errors.is_empty());
    client.stop("sdk_smoketest").unwrap();
    assert!(markers.0.lock().unwrap().1.is_empty());
}
