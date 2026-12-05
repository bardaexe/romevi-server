use std::{collections::BTreeMap,path::PathBuf,time::Duration};
use super::{host::Host,tests::{Fixture,player}};
use darner_script::{Runtime,Side};
use darner_session::{Mode,resource::{self,Event,cache::CachedResource}};
use serde_json::{Value,json};

fn fixture()->Fixture {
    let fixture=Fixture::new();
    let source=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources");
    for name in ["dar_core","mysql-async","essentialmode","esplugin_mysql","async","es_extended"] {
        let destination=fixture.0.join(name);std::fs::create_dir(&destination).unwrap();
        for entry in std::fs::read_dir(source.join(name)).unwrap(){
            let entry=entry.unwrap();
            if entry.path().extension().is_some_and(|extension|extension=="lua") {std::fs::copy(entry.path(),destination.join(entry.file_name())).unwrap();}
        }
    }
    std::fs::write(fixture.0.join("resources.txt"),"es_extended\n").unwrap();fixture
}
fn open_host(fixture:&Fixture)->Host {Host::new(fixture.0.clone(),fixture.0.join("players.sqlite"),Mode::FreeRoam).unwrap()}
fn assertion(runtime:&mut Runtime,name:&str,source:&str,client:bool){
    let files=BTreeMap::from([
        ("fxmanifest.lua".into(),format!("{}_script 'probe.lua'",if client{"client"}else{"server"}).into_bytes()),
        ("probe.lua".into(),source.as_bytes().to_vec()),
    ]);
    let bundle=CachedResource{info:resource::ResourceInfo{name:name.into(),version_hash:resource::cache::version_hash(&files)},files};
    runtime.start(&bundle,None).unwrap();
}
fn event(host:&mut Host,id:u64,name:&str,args:Vec<Value>)->Vec<Event>{
    let request=Event::new(name,args).unwrap().request().unwrap();host.frame(id,&request).unwrap();assert!(host.runtime.errors.is_empty(),"{:?}",host.runtime.errors);host.outgoing();
    host.queues.get_mut(&id).unwrap().drain(..).collect()
}
fn create(host:&mut Host,id:u64){
    let details=json!({"firstName":"Alex","lastName":"River","dateOfBirth":"2000-02-29","appearance":{"model":"jason","components":{}}});
    let result=event(host,id,"dar:request",vec![json!(1),json!("character:create"),json!([1,details])]);
    assert_eq!(result.iter().find(|event|event.name=="dar:response").unwrap().args[1],true);
}

#[test]
fn esx_economy_uses_selected_character_and_persists_without_a_second_player_store(){
    let fixture=fixture();let mut host=open_host(&fixture);host.players(vec![player(1),player(2)]);
    assertion(&mut host.runtime,"before_selection",r#"
        local ESX=exports.es_extended:getSharedObject()
        assert(ESX.GetPlayerFromId(1)==nil and #ESX.GetPlayers()==0)
    "#,false);
    create(&mut host,1);create(&mut host,2);
    assertion(&mut host.runtime,"mutations",r#"
        local ESX=exports.es_extended:getSharedObject()
        local DAR=exports.dar_core:getSharedObject()
        local p=ESX.GetPlayerFromId(1)
        assert(p.getMoney()==500 and p.getAccount('bank').money==2500)
        assert(p.addMoney(25) and p.getMoney()==525 and DAR.GetPlayerFromId(1).getMoney()==525)
        assert(p.setAccountMoney('money',700) and p.getMoney()==700)
        assert(not p.setMoney(-1) and not p.addMoney(0.5) and not p.removeMoney(701))
        assert(not p.addAccountMoney('black_money',20) and p.getAccount('black_money')==nil)
        assert(p.setInventoryItem('water',3) and p.getInventoryItem('water').count==3)
        assert(not p.addInventoryItem('water',1000) and not p.removeInventoryItem('water',4))
        assert(not p.addInventoryItem('unknown',1))
        assert(ESX.DoesJobExist('police',0) and p.setJob('police',0))
        assert(p.getJob().label=='Police' and p.getJob().grade_salary==120)
        assert(not p.setJob('police',99))
        assert(ESX.GetPlayerFromId(2).getMoney()==500)
        assert(ESX.GetPlayerFromIdentifier(p.identifier).source==1)
        assert(exports.esplugin_mysql:savePlayer(1))
        assert(exports.essentialmode:getPlayerFromId(1).getMoney()==700)
        exports('oldPlayer',function() return p end)
    "#,false);
    host.players(vec![player(2)]);
    assertion(&mut host.runtime,"stale_wrapper",r#"assert(not pcall(exports.mutations:oldPlayer().getMoney))"#,false);
    assert!(host.runtime.errors.is_empty(),"{:?}",host.runtime.errors);drop(host);
    let mut restarted=open_host(&fixture);restarted.players(vec![player(1)]);
    let selected=event(&mut restarted,1,"dar:request",vec![json!(1),json!("character:select"),json!([1])]);
    assert_eq!(selected.iter().find(|event|event.name=="dar:response").unwrap().args[1],true);
    assertion(&mut restarted.runtime,"persisted",r#"
        local p=exports.es_extended:getSharedObject().GetPlayerFromId(1)
        assert(p.getMoney()==700 and p.getInventoryItem('water').count==3 and p.getJob().name=='police')
        assert(MySQL.scalar("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('users','user_accounts','user_inventory')",{})==0)
    "#,false);
    assert!(restarted.runtime.errors.is_empty(),"{:?}",restarted.runtime.errors);
}

#[test]
fn esx_callbacks_bind_source_reject_unselected_players_and_deduplicate_replies(){
    let fixture=fixture();let mut host=open_host(&fixture);host.players(vec![player(1),player(2),player(3)]);create(&mut host,1);create(&mut host,2);
    assertion(&mut host.runtime,"callback_consumer",r#"
        local ESX=exports.es_extended:getSharedObject()
        ESX.RegisterServerCallback('probe:reward',function(id,reply)
            local p=ESX.GetPlayerFromId(id)
            assert(p.addMoney(5))
            reply(p.getMoney(),id)
            reply(999999,99)
        end)
        ESX.RegisterUsableItem('water',function(id) assert(ESX.GetPlayerFromId(id).removeInventoryItem('water',1)) end)
        assert(ESX.GetPlayerFromId(1).addInventoryItem('water',1))
    "#,false);
    for id in [1,1,2] {
        let replies=event(&mut host,id,"esx:triggerServerCallback",vec![json!("probe:reward"),json!(7)]);
        let replies=replies.iter().filter(|event|event.name=="esx:serverCallback").collect::<Vec<_>>();
        assert_eq!(replies.len(),1);assert_eq!(replies[0].args,vec![json!(7),json!(505),json!(id)]);
    }
    let rejected=event(&mut host,3,"esx:triggerServerCallback",vec![json!("probe:reward"),json!(7)]);
    assert_eq!(rejected.iter().find(|event|event.name=="esx:serverCallback").unwrap().args[1],false);
    event(&mut host,1,"esx:setAccountMoney",vec![json!("cash"),json!(999999)]);
    event(&mut host,1,"esx:useItem",vec![json!("water")]);event(&mut host,1,"esx:useItem",vec![json!("water")]);
    assertion(&mut host.runtime,"callback_result",r#"
        local ESX=exports.es_extended:getSharedObject()
        assert(ESX.GetPlayerFromId(1).getMoney()==505 and ESX.GetPlayerFromId(2).getMoney()==505)
        assert(ESX.GetPlayerFromId(1).getInventoryItem('water').count==0)
        assert(ESX.GetPlayerFromId(3)==nil)
    "#,false);
    assert!(host.runtime.errors.is_empty(),"{:?}",host.runtime.errors);
}

#[test]
fn mysql_adapter_binds_named_parameters_rolls_back_and_defers_async_callbacks(){
    let fixture=fixture();let mut host=open_host(&fixture);
    assertion(&mut host.runtime,"sql_consumer",r#"
        local SQL=exports['mysql-async']:getSharedObject()
        assert(SQL.backend=='sqlite' and exports.esplugin_mysql:getBackend()=='dar_core/sqlite')
        SQL.Sync.execute('CREATE TABLE probe_sql(id INTEGER PRIMARY KEY, label TEXT UNIQUE, amount INTEGER)',{})
        local label="value'); DROP TABLE probe_sql; -- @name"
        local id=SQL.Sync.insert('INSERT INTO probe_sql(label,amount) VALUES (@name,@amount)',{['@name']=label,amount=3})
        assert(id==1)
        local rows=SQL.Sync.fetchAll("SELECT label, '@name' AS literal FROM probe_sql WHERE amount=@amount OR amount=@amount -- @ignored",{amount=3})
        assert(#rows==1 and rows[1].label==label and rows[1].literal=='@name')
        assert(not pcall(SQL.Sync.fetchScalar,'SELECT @missing',{}))
        assert(not pcall(SQL.Sync.fetchScalar,'SELECT @amount + ?',{amount=3,7}))
        assert(not SQL.Sync.transaction({
            {query='UPDATE probe_sql SET amount=@next WHERE id=@id',parameters={next=9,id=1}},
            {query='INSERT INTO missing_table VALUES (?)',parameters={1}}
        }))
        assert(SQL.Sync.fetchScalar('SELECT amount FROM probe_sql WHERE id=?',{1})==3)
        local stored=SQL.Sync.store('UPDATE probe_sql SET amount=@amount WHERE id=@id')
        assert(SQL.Sync.execute(stored,{amount=4,id=1})==1)
        local done,ready=false,false
        SQL.Async.execute(stored,{amount=8,id=1},function(changed) assert(changed==1);done=true end)
        SQL.ready(function() ready=true end)
        assert(not done and not ready and SQL.Sync.fetchScalar('SELECT amount FROM probe_sql',{})==4)
        exports('verify',function() assert(done and ready and SQL.Sync.fetchScalar('SELECT amount FROM probe_sql',{})==8);return true end)
    "#,false);
    host.runtime.tick(Duration::ZERO,Duration::from_secs(1));
    assertion(&mut host.runtime,"sql_result","assert(exports.sql_consumer:verify())",false);
    assert!(host.runtime.errors.is_empty(),"{:?}",host.runtime.errors);
}

#[test]
fn async_combinators_bound_concurrency_preserve_order_and_complete_once(){
    let fixture=fixture();let mut host=open_host(&fixture);
    assertion(&mut host.runtime,"async_consumer",r#"
        local Async=exports.async:getSharedObject()
        local active,maximum,completed=0,0,0
        local tasks={}
        for index=1,5 do
            tasks[index]=function(done)
                active=active+1;maximum=math.max(maximum,active)
                SetTimeout(0,function() active=active-1;done(index*10);done(-1) end)
            end
        end
        Async.parallelLimit(tasks,2,function(results)
            completed=completed+1
            assert(#results==5)
            for index=1,5 do assert(results[index]==index*10) end
        end)
        assert(active==2 and completed==0)
        local empty=0;Async.series({},function(results) empty=empty+1;assert(#results==0) end);assert(empty==1)
        assert(not pcall(Async.parallelLimit,tasks,0,function() end))
        local ordered={}
        Async.series({function(done) ordered[#ordered+1]=1;done(1) end,function(done) ordered[#ordered+1]=2;done(2) end},function(results) assert(results[1]==1 and results[2]==2) end)
        assert(ordered[1]==1 and ordered[2]==2)
        exports('verify',function() assert(maximum==2 and active==0 and completed==1);return true end)
    "#,false);
    for tick in 0..4 {host.runtime.tick(Duration::from_millis(tick),Duration::from_secs(1));}
    assertion(&mut host.runtime,"async_result","assert(exports.async_consumer:verify())",false);
    assert!(host.runtime.errors.is_empty(),"{:?}",host.runtime.errors);
}

#[test]
fn esx_dependency_order_server_privacy_and_client_profile_events_are_real(){
    let fixture=fixture();let host=open_host(&fixture);
    let names=host.bundles.iter().map(|bundle|bundle.client.info.name.as_str()).collect::<Vec<_>>();
    let index=|name|names.iter().position(|candidate|*candidate==name).unwrap();
    assert!(index("mysql-async")<index("esplugin_mysql")&&index("essentialmode")<index("esplugin_mysql")&&index("esplugin_mysql")<index("es_extended")&&index("async")<index("es_extended"));
    assert!(host.bundles.iter().all(|bundle|!bundle.client.files.contains_key("server.lua")));
    let mut client=Runtime::new(Side::Client);
    for bundle in &host.bundles{client.start(&bundle.client,None).unwrap();}
    assertion(&mut client,"client_consumer",r#"
        local loaded,updates=0,0
        AddEventHandler('esx:playerLoaded',function(data) loaded=loaded+1;assert(data.money==500) end)
        AddEventHandler('esx:playerData',function(data) updates=updates+1;assert(data.money==650) end)
        exports('verify',function()
            local ESX=exports.es_extended:getSharedObject()
            assert(ESX.IsPlayerLoaded() and ESX.GetPlayerData().money==650 and loaded==1 and updates==1)
            return true
        end)
    "#,true);
    for cash in [500,650] {
        client.dispatch(&Event::new("dar:playerData",vec![json!({"name":"Alex River","accounts":{"cash":cash,"bank":2500},"inventory":{"water":2},"job":{"name":"unemployed","grade":0}})]).unwrap(),None);
        let local=client.drain();for outbound in local{if let darner_script::Outbound::Local(event)=outbound{client.dispatch(&event,None);}}
    }
    assertion(&mut client,"client_result","assert(exports.client_consumer:verify())",true);
    client.dispatch(&Event::new("dar:characterRequired",vec![]).unwrap(),None);
    assertion(&mut client,"client_logout","local ESX=exports.es_extended:getSharedObject(); assert(not ESX.IsPlayerLoaded() and next(ESX.GetPlayerData())==nil)",true);
    assert!(client.errors.is_empty(),"{:?}",client.errors);
    assert!(Host::new(fixture.0.clone(),fixture.0.join("story.sqlite"),Mode::Story).is_err());
}
