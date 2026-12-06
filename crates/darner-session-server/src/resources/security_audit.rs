//! Trusted server-Lua diagnostic sink. This is not a network event or an enforcement API.
use std::sync::Weak;
use darner_script::mlua::{self, Lua};
use crate::Shared;

pub(super) fn install(lua: &Lua, resource: &str, server: Option<Weak<Shared>>) -> mlua::Result<()> {
    let owner = resource.to_owned();
    lua.globals().set("RecordSecurityRefusal", lua.create_function(move |lua, (category, detail): (String, String)| {
        let category = match category.as_str() {
            "money_refused" => "money_refused",
            "item_refused" => "item_refused",
            "weapon_refused" => "weapon_refused",
            "teleport_refused" => "teleport_refused",
            "resource_refused" => "resource_refused",
            "callback_refused" => "callback_refused",
            _ => return Err(mlua::Error::runtime("unknown security refusal category")),
        };
        if detail.len() > 160 || detail.chars().any(char::is_control) { return Err(mlua::Error::runtime("invalid security refusal detail")); }
        // The runtime installs source for the currently executing server event.
        // There is deliberately no player argument that a client payload can select.
        let player = lua.globals().get::<Option<u64>>("source")?.unwrap_or(0);
        if player == 0 { return Ok(false); }
        let Some(shared) = server.as_ref().and_then(Weak::upgrade) else { return Ok(false); };
        shared.audit.refusal(category, player, &format!("resource={owner} {detail}"));
        Ok(true)
    })?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeMap, sync::Arc};
    use darner_script::ScriptPlayer;
    use darner_session::{Mode, resource::Event};
    use serde_json::json;
    use crate::{Server, ServerOptions, MissionTable};

    fn server() -> Server {
        Server::bind(ServerOptions { listen:"127.0.0.1:0".parse().unwrap(), mode:Mode::Story, capacity:2, host_key:String::new(),guest_key:String::new(),missions:MissionTable::default() }).unwrap()
    }
    #[test]
    fn unknown_callback_is_attributed_to_sender_and_cannot_change_saved_money() {
        // Given actual core Lua scripts, SQLite persistence, and one authenticated script player.
        let fixture = super::super::tests::Fixture::new();
        let core = fixture.0.join("dar_core"); std::fs::create_dir(&core).unwrap();
        let source = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/dar_core");
        for file in std::fs::read_dir(source).unwrap() { let file=file.unwrap(); std::fs::copy(file.path(),core.join(file.file_name())).unwrap(); }
        let server = server(); let database = fixture.0.join("audit.sqlite");
        let mut host = super::super::host::Host::with_world(fixture.0.clone(),database.clone(),Mode::Story,Some(vec!["dar_core".into()]),Some(Arc::downgrade(&server.shared))).unwrap();
        host.players(vec![ScriptPlayer { id:1,name:"Fixture".into(),identifier:Some("leonida:1".into()),coords:None,dead:None }]);
        let db = rusqlite::Connection::open(database).unwrap();
        let before: String = db.query_row("SELECT data FROM dar_players WHERE identifier='leonida:1'",[],|row|row.get(0)).unwrap();
        // When the client tries an unregistered grant callback with another player ID in its arguments.
        let request = Event::new("dar:request",vec![json!(1),json!("grantMoney"),json!([999,1000000])]).unwrap();
        host.frame(1,&request.request().unwrap()).unwrap(); host.outgoing();
        // Then the real database is unchanged and the server audit attributes refusal to sender 1.
        let after: String = db.query_row("SELECT data FROM dar_players WHERE identifier='leonida:1'",[],|row|row.get(0)).unwrap();
        assert_eq!(before,after);
        let audit = server.shared.audit.snapshot();
        assert!(audit["events"].as_array().unwrap().iter().any(|e|e["category"]=="callback_refused" && e["player"]=="1"));
        assert!(host.runtime.errors.is_empty(),"{:?}",host.runtime.errors);
    }
    #[test]
    fn source_is_runtime_context_not_client_argument() {
        // Given a server runtime with a trusted audit callback.
        let server=server(); let mut runtime=darner_script::Runtime::new(darner_script::Side::Server);
        let weak=Arc::downgrade(&server.shared);
        runtime.configure(move |name,lua|install(lua,name,Some(weak.clone())));
        let files=BTreeMap::from([("fxmanifest.lua".into(),b"server_script 'server.lua'".to_vec()),("server.lua".into(),b"RegisterNetEvent('fixture',function(target) RecordSecurityRefusal('item_refused','invalid item') end)".to_vec())]);
        let resource=darner_session::resource::cache::CachedResource {info:darner_session::resource::ResourceInfo{name:"audit_fixture".into(),version_hash:darner_session::resource::cache::version_hash(&files)},files};
        runtime.start(&resource,None).unwrap();
        // When a sender passes an unrelated target, then audit still uses the runtime sender.
        runtime.dispatch(&Event::new("fixture",vec![json!(999)]).unwrap(),Some(7));
        assert_eq!(server.shared.audit.snapshot()["events"][0]["player"],"7");
    }
}
