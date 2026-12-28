// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The JSON Schemas of server.toml, mods.toml and relay.toml, for editors: every table and key with what it
//! takes, its default and what it is for, made from the same lists the readers walk. The docs
//! site serves them at the address the starters' first line names.
use crate::model::Api;
use anyhow::Context;
use romevi_relay::config::{KEYS as RELAY_KEYS, MAX_LIMIT, Takes as RelayTakes};
use romevi_server::{
    config::{
        FileKey, MAX_EVENT_ZONE_RADIUS, MIN_EVENT_ZONE_RADIUS, Setting, Shape, Takes, When,
        keys::{EVENT_ZONE_KEYS, MAX_BLOCKED_NAME, MAX_NAME, OCCLUDER_KEYS, PRINCIPAL_KEYS},
        typed::written,
    },
    console::REGISTRY,
    mods::keys as mod_keys,
};
use serde_json::{Map, Value, json};

/// The draft the schemas are written in: one the TOML extensions of editors read.
const DRAFT: &str = "http://json-schema.org/draft-07/schema#";
/// Where the docs site serves the schemas.
const SCHEMAS: &str = "https://docs.romevi.net/schema";
/// A setting's page there.
const SETTING_PAGE: &str = "https://docs.romevi.net/reference/setting";
/// One word, without white space.
const WORD: &str = "^\\S+$";
/// Where a principal's table is described: it holds the tables that continue its name.
const PRINCIPAL: &str = "#/definitions/principal";

/// server.schema.json: server.toml, the files it includes and secrets.toml.
pub fn server(api: &Api) -> anyhow::Result<String> {
    let mut root = table();
    for setting in REGISTRY.settings() {
        let mut schema = setting_schema(setting)?;
        describe(&mut schema, api, setting.name, setting.when, true)?;
        if setting.secret {
            let said = schema["description"].as_str().unwrap_or_default();
            schema["description"] = format!("{said} In secrets.toml only.").into();
        }
        put(&mut root, setting.place.table, setting.place.key, schema)?;
    }
    for key in REGISTRY.keys {
        let mut schema = key_schema(key);
        let set = key.setting_name();
        let name = set.map_or_else(|| key.place.to_string(), str::to_owned);
        describe(&mut schema, api, &name, key.when, set.is_some())?;
        put(&mut root, key.place.table, key.place.key, schema)?;
    }
    root["definitions"] = json!({ "principal": principal() });
    finish(
        root,
        "server",
        "ROME VI server configuration: server.toml, the files it includes and secrets.toml",
    )
}

/// relay.schema.json: relay.toml.
pub fn relay() -> anyhow::Result<String> {
    let mut root = table();
    for key in RELAY_KEYS {
        let mut schema = match key.takes {
            RelayTakes::Address | RelayTakes::Public | RelayTakes::Secret => {
                json!({ "type": "string" })
            }
            RelayTakes::Limit(least) => {
                json!({ "type": "integer", "minimum": least, "maximum": MAX_LIMIT })
            }
            RelayTakes::Level => {
                json!({ "type": "string", "enum": romevi_relay::log::Level::NAMES })
            }
        };
        if let Some(default) = key.default {
            schema["default"] = toml_value(default)?;
        }
        schema["description"] = key.help.into();
        put(&mut root, key.table, key.key, schema)?;
    }
    finish(root, "relay", "ROME VI relay configuration: relay.toml")
}

/// mods.schema.json: mods.toml.
pub fn mods() -> anyhow::Result<String> {
    let text = || json!({ "type": "string", "minLength": 1, "maxLength": mod_keys::MAX_TEXT });
    let keys = mod_keys::KEYS.iter().map(|key| {
        let mut schema = match key.takes {
            mod_keys::Takes::Text => text(),
            mod_keys::Takes::Word(words) => json!({ "type": "string", "enum": words }),
            mod_keys::Takes::Yes => json!({ "type": "boolean" }),
            mod_keys::Takes::Texts => json!({ "type": ["array", "string"], "items": text() }),
        };
        schema["description"] = format!("{}\n\n{}", key.help, key.example).into();
        (key.name.to_owned(), schema)
    });
    let one = json!({
        "type": "object",
        "description": "A mod every player of this server has. The name after \"mod.\" is yours to choose.",
        "properties": keys.collect::<Map<String, Value>>(),
        "anyOf": [{ "required": ["source"] }, { "required": ["path"] }],
        "additionalProperties": false,
    });
    let mut root = table();
    let all = json!({
        "type": "object",
        "propertyNames": { "pattern": "^[a-z0-9_-]{1,48}$" },
        "additionalProperties": one,
    });
    put(&mut root, "", mod_keys::TABLE, all)?;
    finish(root, "mods", "ROME VI server mods: mods.toml")
}

/// The file of `root`: the schema the docs site serves as `name`.
pub(crate) fn finish(mut root: Value, name: &str, title: &str) -> anyhow::Result<String> {
    root["$schema"] = DRAFT.into();
    root["$id"] = format!("{SCHEMAS}/{name}.json").into();
    root["title"] = title.into();
    let mut text = serde_json::to_string_pretty(&root)?;
    text.push('\n');
    Ok(text)
}

/// A table that takes the keys of its `properties` and no other.
pub(crate) fn table() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

/// Puts `schema` at `key` of `path` (tables joined by dots) under `root`, making the tables.
fn put(root: &mut Value, path: &str, key: &str, schema: Value) -> anyhow::Result<()> {
    let mut at = root;
    for name in path.split('.').filter(|name| !name.is_empty()) {
        at = properties(at)?.entry(name).or_insert_with(table);
    }
    properties(at)?.insert(key.to_owned(), schema);
    Ok(())
}

pub(crate) fn properties(table: &mut Value) -> anyhow::Result<&mut Map<String, Value>> {
    let properties = table.get_mut("properties").and_then(Value::as_object_mut);
    properties.context("a key is in a table that takes keys")
}

/// The words of a key's hover, with its console line (when `set` takes its `name`) and its page.
fn describe(
    schema: &mut Value,
    api: &Api,
    name: &str,
    when: When,
    has_set: bool,
) -> anyhow::Result<()> {
    let entry = api.settings.iter().find(|entry| entry.name == name);
    let entry = entry.with_context(|| format!("the reference has no setting `{name}`"))?;
    let mut said = entry.summary.clone();
    match when {
        When::Start => said.push_str("\n\nRead when the server starts."),
        When::Live if has_set => said.push_str(&format!("\n\nConsole: `set {name}`.")),
        When::Live => {}
    }
    schema["description"] = said.into();
    schema["x-taplo"] = json!({ "links": { "key": format!("{SETTING_PAGE}/{name}") } });
    Ok(())
}

fn setting_schema(setting: &Setting) -> anyhow::Result<Value> {
    let mut schema = match setting.takes {
        Takes::Switch => json!({ "type": "boolean" }),
        Takes::Whole(low, high, _) => json!({ "type": "integer", "minimum": low, "maximum": high }),
        Takes::Number(low, high, _) => json!({ "type": "number", "minimum": low, "maximum": high }),
        Takes::Choice(words) => json!({ "type": "string", "enum": words }),
        Takes::Text => json!({ "type": "string" }),
        Takes::List { most } => json!({
            "type": "array",
            "items": { "type": "string", "pattern": WORD },
            "maxItems": most,
        }),
        Takes::Points { most } => json!({
            "type": "array",
            "items": numbers(3, 4),
            "maxItems": most,
        }),
    };
    if let Some(default) = setting.default.shown() {
        schema["default"] = toml_value(&written(setting.takes, &default))?;
    }
    Ok(schema)
}

/// A list of `least` to `most` numbers.
fn numbers(least: usize, most: usize) -> Value {
    json!({
        "type": "array",
        "items": { "type": "number" },
        "minItems": least,
        "maxItems": most,
    })
}

fn key_schema(key: &FileKey) -> Value {
    match key.shape {
        Shape::Files => json!({
            "type": "array",
            "items": { "type": "string", "pattern": "\\.toml$" },
        }),
        Shape::Name => json!({ "type": "string", "minLength": 1, "maxLength": MAX_NAME }),
        Shape::Slots => json!({
            "type": "integer",
            "minimum": romevi_session::PLAYER_FLOOR,
            "maximum": romevi_session::PLAYER_CEILING,
        }),
        Shape::Address => json!({
            "type": "string",
            "default": romevi_session::DEFAULT_ADDRESS,
        }),
        Shape::BlockedNames => json!({
            "type": "array",
            "items": { "type": "string", "pattern": WORD, "maxLength": MAX_BLOCKED_NAME },
        }),
        Shape::Resources => json!({ "type": "array", "items": { "type": "string" } }),
        Shape::Occluders => json!({ "type": "object", "additionalProperties": occluder() }),
        Shape::EventZones => json!({ "type": "object", "additionalProperties": event_zone() }),
        Shape::Permissions => json!({
            "type": "object",
            "additionalProperties": { "$ref": PRINCIPAL },
        }),
        Shape::Variables => json!({
            "type": "object",
            "additionalProperties": {
                "type": ["string", "number", "boolean", "object"],
                "additionalProperties": { "type": ["string", "number", "boolean"] },
            },
        }),
    }
}

/// A box that blocks sight.
fn occluder() -> Value {
    let [center, size, heading] = OCCLUDER_KEYS;
    let three = |what: &str| {
        let mut list = numbers(3, 3);
        list["description"] = what.into();
        list
    };
    json!({
        "type": "object",
        "properties": {
            center: three("The box's centre: [x, y, z]."),
            size: three("The box's full sides in metres: across, along and up."),
            heading: {
                "type": "number",
                "default": 0,
                "description": "The box's heading in degrees about the up axis.",
            },
        },
        "required": [center, size],
        "additionalProperties": false,
    })
}

/// A zone free of the game's street events.
fn event_zone() -> Value {
    let [center, radius] = EVENT_ZONE_KEYS;
    let mut middle = numbers(3, 3);
    middle["description"] = "The zone's middle: [x, y, z].".into();
    json!({
        "type": "object",
        "properties": {
            center: middle,
            radius: {
                "type": "number",
                "minimum": MIN_EVENT_ZONE_RADIUS,
                "maximum": MAX_EVENT_ZONE_RADIUS,
                "description": "How far the zone reaches from its middle, in metres.",
            },
        },
        "required": [center, radius],
        "additionalProperties": false,
    })
}

/// A principal: its four lists, or the tables that continue its name.
fn principal() -> Value {
    let said = [
        "Who belongs to it: accounts, groups, resources.",
        "The principals whose permissions it has too.",
        "The objects it may use: command.kick, myresource.feature.",
        "The objects it may not use; a deny always wins.",
    ];
    let lists = PRINCIPAL_KEYS.iter().zip(said).map(|(key, what)| {
        let list = json!({
            "type": "array",
            "items": { "type": "string", "pattern": WORD },
            "description": what,
        });
        ((*key).to_owned(), list)
    });
    json!({
        "type": "object",
        "properties": lists.collect::<Map<String, Value>>(),
        "additionalProperties": { "$ref": PRINCIPAL },
    })
}

/// The JSON of a TOML value.
fn toml_value(text: &str) -> anyhow::Result<Value> {
    let table: Map<String, Value> = toml::from_str(&format!("value = {text}"))?;
    table.get("value").cloned().context("a TOML value")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keys of `table`'s schema, nested tables' joined by dots.
    fn keys(schema: &Value, path: &str, found: &mut Vec<String>) {
        for (name, inner) in schema["properties"].as_object().unwrap() {
            let full = if path.is_empty() {
                name.clone()
            } else {
                format!("{path}.{name}")
            };
            match inner.get("properties") {
                Some(_) => keys(inner, &full, found),
                None => found.push(full),
            }
        }
    }

    #[test]
    fn the_schema_has_every_key_of_the_file_and_no_other() {
        let api = crate::build::build(&crate::root()).unwrap();
        let schema: Value = serde_json::from_str(&server(&api).unwrap()).unwrap();
        let mut found = Vec::new();
        keys(&schema, "", &mut found);
        found.sort();
        let mut places: Vec<String> = REGISTRY.places().map(|place| place.to_string()).collect();
        places.sort();
        assert_eq!(found, places);
        let rays = &schema["properties"]["visibility"]["properties"]["rays"];
        assert_eq!(rays["default"], 600);
        assert_eq!(
            (&rays["minimum"], &rays["maximum"]),
            (&json!(50), &json!(5000))
        );

        let schema: Value = serde_json::from_str(&relay().unwrap()).unwrap();
        let mut found = Vec::new();
        keys(&schema, "", &mut found);
        found.sort();
        let mut places: Vec<String> = RELAY_KEYS
            .iter()
            .map(|key| format!("{}.{}", key.table, key.key))
            .collect();
        places.sort();
        assert_eq!(found, places);
    }
}
