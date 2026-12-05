use std::{collections::BTreeMap, sync::{Arc, Mutex}};
use serde::{Deserialize, Serialize};
use crate::sandbox::Sandbox;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Manifest {
    pub client_scripts: Vec<String>,
    pub server_scripts: Vec<String>,
    pub shared_scripts: Vec<String>,
    pub files: Vec<String>,
    pub dependencies: Vec<String>,
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> mlua::Result<Self> {
        let vm = Sandbox::new()?;
        let lists = Arc::new(Mutex::new(BTreeMap::<String, Vec<String>>::new()));
        for name in ["client_scripts", "server_scripts", "shared_scripts", "files", "dependencies"] {
            let lists = Arc::clone(&lists);
            let function = vm.lua.create_function(move |_, values: mlua::Value| {
                let values = match values {
                    mlua::Value::String(value) => vec![value.to_str()?.to_owned()],
                    mlua::Value::Table(values) => values.sequence_values::<String>().collect::<mlua::Result<Vec<_>>>()?,
                    _ => return Err(mlua::Error::runtime("manifest entries must be strings")),
                };
                if values.len() > 64 { return Err(mlua::Error::runtime("too many manifest entries")); }
                let mut lists = lists.lock().map_err(|error| mlua::Error::runtime(error.to_string()))?;
                lists.entry(name.into()).or_default().extend(values);
                Ok(())
            })?;
            vm.lua.globals().set(name, function.clone())?;
            let singular = match name { "dependencies" => "dependency", "files" => "file", _ => name.trim_end_matches('s') };
            vm.lua.globals().set(singular, function)?;
        }
        for name in ["fx_version", "game", "lua54", "author", "description", "version"] {
            vm.lua.globals().set(name, vm.lua.create_function(|_, _: mlua::Value| Ok(()))?)?;
        }
        vm.exec(bytes, "@fxmanifest.lua")?;
        let mut lists = lists.lock().map_err(|error| mlua::Error::runtime(error.to_string()))?;
        let result = Self {
            client_scripts: lists.remove("client_scripts").unwrap_or_default(),
            server_scripts: lists.remove("server_scripts").unwrap_or_default(),
            shared_scripts: lists.remove("shared_scripts").unwrap_or_default(),
            files: lists.remove("files").unwrap_or_default(),
            dependencies: lists.remove("dependencies").unwrap_or_default(),
        };
        for path in result.client_scripts.iter().chain(&result.server_scripts).chain(&result.shared_scripts).chain(&result.files) {
            darner_session::resource::validate_path(path).map_err(mlua::Error::external)?;
        }
        for dependency in &result.dependencies { darner_session::resource::validate_name(dependency).map_err(mlua::Error::external)?; }
        if result.client_scripts.len() + result.server_scripts.len() + result.shared_scripts.len() + result.files.len() > 63 { return Err(mlua::Error::runtime("resource file limit")); }
        Ok(result)
    }

    pub fn client_manifest(&self) -> mlua::Result<Vec<u8>> {
        let mut manifest = String::from("fx_version 'cerulean'\ngame 'darner'\nlua54 'yes'\n");
        for (name, paths) in [("client_scripts", &self.client_scripts), ("shared_scripts", &self.shared_scripts), ("files", &self.files), ("dependencies", &self.dependencies)] {
            manifest.push_str(name); manifest.push_str(" {\n");
            for path in paths { manifest.push_str(&format!("  '{path}',\n")); }
            manifest.push_str("}\n");
        }
        Ok(manifest.into_bytes())
    }
}
