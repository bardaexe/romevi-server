//! Trusted server-Lua diagnostic sink. This is not a network event or an enforcement API.
use std::sync::Weak;
use romevi_script::mlua::{self, Lua};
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
    use romevi_session::{Mode, resource::Event};
    use serde_json::json;
    use crate::{Server, ServerOptions, MissionTable};

    fn server() -> Server {
        Server::bind(ServerOptions { listen:"127.0.0.1:0".parse().unwrap(), mode:Mode::Story, capacity:2, host_key:String::new(),guest_key:String::new(),missions:MissionTable::default() }).unwrap()
    }
    #[test]
    fn source_is_runtime_context_not_client_argument() {
        // Given a server runtime with a trusted audit callback.
        let server=server(); let mut runtime=romevi_script::Runtime::new(romevi_script::Side::Server);
        let weak=Arc::downgrade(&server.shared);
        runtime.configure(move |name,lua|install(lua,name,Some(weak.clone())));
        let files=BTreeMap::from([("manifest.lua".into(),b"server_script 'server.lua'".to_vec()),("server.lua".into(),b"RegisterNetEvent('fixture',function(target) RecordSecurityRefusal('item_refused','invalid item') end)".to_vec())]);
        let resource=romevi_session::resource::cache::CachedResource {info:romevi_session::resource::ResourceInfo{name:"audit_fixture".into(),version_hash:romevi_session::resource::cache::version_hash(&files)},files};
        runtime.start(&resource,None).unwrap();
        // When a sender passes an unrelated target, then audit still uses the runtime sender.
        runtime.dispatch(&Event::new("fixture",vec![json!(999)]).unwrap(),Some(7));
        assert_eq!(server.shared.audit.snapshot()["events"][0]["player"],"7");
    }
}
