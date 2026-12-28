// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The JSON Schema of a resource's manifest.toml, for editors: every key with what it takes and
//! what it is for, made from the list the reader walks. The docs site serves it beside those of
//! the server's own files.
use crate::config_schema::{finish, properties, table};
use crate::model::Api;
use anyhow::Context;
use romevi_script::reference::{List, MAX_ENTRIES, MAX_LISTED, MAX_TEXT, TAKES, Takes};
use romevi_session::{
    assets::limits::{MAX_DATA_FILES, MAX_REPLACE},
    gfx, nui, permission,
};
use serde_json::{Map, Value, json};

/// A key's page on the docs site.
const KEY_PAGE: &str = "https://docs.romevi.net/reference/manifest";
/// One line: no control character.
const ONE_LINE: &str = "^[^\\u0000-\\u001f\\u007f-\\u009f]*$";

/// manifest.schema.json: a resource's manifest.toml.
pub fn manifest(api: &Api) -> anyhow::Result<String> {
    let mut root = table();
    for (key, takes) in TAKES {
        let entry = api.manifest.iter().find(|entry| entry.name == key);
        let entry = entry.with_context(|| format!("the reference has no manifest key `{key}`"))?;
        let mut schema = takes_schema(takes);
        schema["description"] = entry.summary.clone().into();
        schema["x-taplo"] = json!({ "links": { "key": format!("{KEY_PAGE}/{key}") } });
        properties(&mut root)?.insert(key.to_owned(), schema);
    }
    finish(root, "manifest", "ROME VI resource manifest: manifest.toml")
}

fn takes_schema(takes: Takes) -> Value {
    match takes {
        Takes::List(list) => json!({
            "type": "array",
            "items": { "type": "string", "minLength": 1 },
            "maxItems": most(list),
        }),
        Takes::Text => json!({ "type": "string", "maxLength": MAX_TEXT, "pattern": ONE_LINE }),
        Takes::Page => json!({ "type": "string", "minLength": 1 }),
        Takes::Switch => json!({ "type": "boolean", "default": false }),
        Takes::Permissions => permissions(),
        Takes::DataFiles => json!({
            "type": "array",
            "items": data_file(),
            "maxItems": MAX_DATA_FILES,
        }),
    }
}

/// The most entries `list` takes.
fn most(list: List) -> usize {
    match list {
        List::Scripts => MAX_LISTED,
        List::UiSites => nui::MAX_SITES,
        List::DuiPages => nui::MAX_DUI_PAGES,
        List::GfxMovies => gfx::limits::MAX_LISTED,
        List::Replace => MAX_REPLACE,
        _ => MAX_ENTRIES,
    }
}

fn permissions() -> Value {
    let reason = json!({
        "type": "string",
        "minLength": 1,
        "maxLength": permission::MAX_REASON,
        "pattern": ONE_LINE,
        "description": "Why, in words the player reads before they join.",
    });
    let names = permission::NAMES.map(|name| (name.to_owned(), reason.clone()));
    json!({
        "type": "object",
        "properties": names.into_iter().collect::<Map<String, Value>>(),
        "additionalProperties": false,
    })
}

fn data_file() -> Value {
    json!({
        "type": "object",
        "properties": {
            "file": {
                "type": "string",
                "description": "The file's path in the resource, not under stream/: .meta, .xml or .zmt.",
            },
            "as": {
                "type": "string",
                "description": "The game's own name for the file it stands in for.",
            },
        },
        "required": ["file", "as"],
        "additionalProperties": false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schema_has_every_key_of_a_manifest_and_no_other() {
        let api = crate::build::build(&crate::root()).unwrap();
        let schema: Value = serde_json::from_str(&manifest(&api).unwrap()).unwrap();
        let mut found: Vec<&String> = schema["properties"].as_object().unwrap().keys().collect();
        found.sort();
        let mut keys = romevi_script::reference::MANIFEST_KEYS.to_vec();
        keys.sort_unstable();
        assert_eq!(found, keys);
        assert_eq!(
            schema["$id"],
            "https://docs.romevi.net/schema/manifest.json"
        );
        assert_eq!(schema["properties"]["ui_sites"]["maxItems"], nui::MAX_SITES);
    }
}
