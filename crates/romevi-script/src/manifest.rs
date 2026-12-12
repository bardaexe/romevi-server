use crate::sandbox::Sandbox;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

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
        for name in [
            "client_scripts",
            "server_scripts",
            "shared_scripts",
            "files",
            "dependencies",
        ] {
            let lists = Arc::clone(&lists);
            let function = vm.lua.create_function(move |_, values: mlua::Value| {
                let values = match values {
                    mlua::Value::String(value) => vec![value.to_str()?.to_owned()],
                    mlua::Value::Table(values) => values
                        .sequence_values::<String>()
                        .collect::<mlua::Result<Vec<_>>>()?,
                    _ => return Err(mlua::Error::runtime("manifest entries must be strings")),
                };
                if values.len() > 64 {
                    return Err(mlua::Error::runtime("too many manifest entries"));
                }
                let mut lists = lists
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                lists.entry(name.into()).or_default().extend(values);
                Ok(())
            })?;
            vm.lua.globals().set(name, function.clone())?;
            let singular = match name {
                "dependencies" => "dependency",
                "files" => "file",
                _ => name.trim_end_matches('s'),
            };
            vm.lua.globals().set(singular, function)?;
        }
        // Anything else a manifest says (fx_version, author, ui_page, data_file 'X' 'y', ...) is
        // not ours to read: every unknown name is a call that does nothing and can be chained.
        let ignore: mlua::Function = vm
            .lua
            .load("local ignore; ignore = function() return ignore end; return ignore")
            .eval()?;
        let unknown = vm.lua.create_table()?;
        unknown.set(
            "__index",
            vm.lua
                .create_function(move |_, _: mlua::MultiValue| Ok(ignore.clone()))?,
        )?;
        vm.lua.globals().set_metatable(Some(unknown))?;
        vm.exec(bytes, "@manifest.lua")?;
        let mut lists = lists
            .lock()
            .map_err(|error| mlua::Error::runtime(error.to_string()))?;
        let result = Self {
            client_scripts: lists.remove("client_scripts").unwrap_or_default(),
            server_scripts: lists.remove("server_scripts").unwrap_or_default(),
            shared_scripts: lists.remove("shared_scripts").unwrap_or_default(),
            files: lists.remove("files").unwrap_or_default(),
            dependencies: lists.remove("dependencies").unwrap_or_default(),
        };
        for path in result
            .client_scripts
            .iter()
            .chain(&result.server_scripts)
            .chain(&result.shared_scripts)
            .chain(&result.files)
        {
            romevi_session::resource::validate_path(path).map_err(mlua::Error::external)?;
        }
        for dependency in &result.dependencies {
            romevi_session::resource::validate_name(dependency).map_err(mlua::Error::external)?;
        }
        if result.client_scripts.len()
            + result.server_scripts.len()
            + result.shared_scripts.len()
            + result.files.len()
            > 63
        {
            return Err(mlua::Error::runtime("resource file limit"));
        }
        Ok(result)
    }

    pub fn client_manifest(&self) -> mlua::Result<Vec<u8>> {
        let mut manifest = String::new();
        for (name, paths) in [
            ("client_scripts", &self.client_scripts),
            ("shared_scripts", &self.shared_scripts),
            ("files", &self.files),
            ("dependencies", &self.dependencies),
        ] {
            manifest.push_str(name);
            manifest.push_str(" {\n");
            for path in paths {
                manifest.push_str(&format!("  '{path}',\n"));
            }
            manifest.push_str("}\n");
        }
        Ok(manifest.into_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::Manifest;

    #[test]
    fn reads_what_it_needs_and_ignores_the_rest() {
        let source = br#"
            fx_version 'cerulean'
            game 'gta5'
            author 'someone'
            lua54 'yes'
            ui_page 'html/index.html'
            data_file 'DLC_ITYP_REQUEST' 'stream/props.ytyp'
            games { 'gta5', 'rdr3' }
            client_script 'client.lua'
            server_scripts { 'server.lua', 'db.lua' }
            files { 'data/items.json' }
            dependency 'base'
        "#;
        let manifest = Manifest::parse(source).unwrap();
        assert_eq!(manifest.client_scripts, ["client.lua"]);
        assert_eq!(manifest.server_scripts, ["server.lua", "db.lua"]);
        assert_eq!(manifest.files, ["data/items.json"]);
        assert_eq!(manifest.dependencies, ["base"]);
    }

    #[test]
    fn the_client_copy_lists_only_what_the_client_needs() {
        let manifest =
            Manifest::parse(b"server_script 'server.lua'\nclient_script 'client.lua'").unwrap();
        let client = String::from_utf8(manifest.client_manifest().unwrap()).unwrap();
        assert!(client.contains("'client.lua'") && !client.contains("server.lua"));
        assert_eq!(
            Manifest::parse(client.as_bytes()).unwrap().client_scripts,
            ["client.lua"]
        );
    }
}
