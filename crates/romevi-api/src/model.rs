// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `docs/api/romevi-api.json`: what the documentation site, the MCP server and the editor
//! extension read. `docs/api/romevi-api.schema.json` describes it; raise [`SCHEMA_VERSION`]
//! when a field changes meaning or goes away (adding one does not need it).
use crate::docs::{Example, Field, Operator, Param, Return};
use serde::Serialize;
use std::collections::BTreeMap;

/// 2: classes and groups (`classes`, `shapes`, `reasons`, `globals`, `page`); nothing lives
/// outside a class. 3: no `events` (protocol 19 types the server's orders to games, and scripts
/// hear the server only through hooks), so no `counts.events` and no id kind `event`.
pub const SCHEMA_VERSION: u32 = 4;

#[derive(Serialize)]
pub struct Api {
    pub schema_version: u32,
    /// How to make it again.
    pub generated_by: &'static str,
    /// The session protocol this server speaks.
    pub protocol: String,
    /// The game build the natives are of.
    pub game_build: String,
    /// What each kind of id names: `ref:class/` and the rest.
    pub id_kinds: BTreeMap<&'static str, &'static str>,
    pub counts: BTreeMap<&'static str, usize>,
    /// The classes, groups and value types, each with its members.
    pub classes: Vec<Class>,
    pub shapes: Vec<Shape>,
    pub reasons: Vec<Reason>,
    pub globals: Vec<Global>,
    pub page: Vec<PageMember>,
    pub commands: Vec<Command>,
    pub settings: Vec<Setting>,
    pub convars: Vec<Convar>,
    pub manifest: Vec<ManifestKey>,
    pub aces: Vec<Ace>,
    pub principals: Vec<Principal>,
    pub natives: Natives,
}

#[derive(Serialize)]
pub struct Class {
    pub id: String,
    pub name: String,
    /// `class` (it has objects), `group` (functions only) or `value` (a vector).
    pub kind: String,
    /// `server`, `ingame`.
    pub sides: Vec<String>,
    /// The class it builds on.
    pub extends: Option<String>,
    /// Whether scripts find it by its name: false for a class whose objects only come from
    /// other calls (`Handler`).
    pub global: bool,
    pub summary: String,
    pub description: String,
    /// Calling the class itself (`Vector3(x, y, z)`).
    pub call: Option<Member>,
    pub operators: Vec<Operator>,
    pub properties: Vec<Property>,
    pub functions: Vec<Member>,
    pub methods: Vec<Member>,
    pub hooks: Vec<Hook>,
    pub since: Option<String>,
    pub see: Vec<String>,
    pub examples: Vec<Example>,
    pub defined_in: String,
}

#[derive(Serialize)]
pub struct Member {
    /// `ref:function/Player.Get`, `ref:method/Player:Spawn`; a call's is its class's.
    pub id: String,
    pub name: String,
    pub sides: Vec<String>,
    pub summary: String,
    pub description: String,
    pub params: Vec<Param>,
    pub returns: Vec<Return>,
    pub reasons: Vec<String>,
    pub waits: bool,
    pub since: Option<String>,
    pub see: Vec<String>,
    pub examples: Vec<Example>,
    pub defined_in: String,
}

#[derive(Serialize)]
pub struct Property {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub sides: Vec<String>,
    pub summary: String,
    pub description: String,
    pub since: Option<String>,
    pub see: Vec<String>,
    pub examples: Vec<Example>,
    pub defined_in: String,
}

#[derive(Serialize)]
pub struct Hook {
    pub id: String,
    pub name: String,
    pub sides: Vec<String>,
    /// What the registering call takes before the handler.
    pub params: Vec<Param>,
    /// What the handler gets.
    pub args: Vec<Param>,
    /// A handler that returns `false` refuses.
    pub asks: bool,
    pub summary: String,
    pub description: String,
    pub since: Option<String>,
    pub see: Vec<String>,
    pub examples: Vec<Example>,
    pub defined_in: String,
}

#[derive(Serialize)]
pub struct Shape {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub description: String,
    pub fields: Vec<Field>,
    pub since: Option<String>,
    pub see: Vec<String>,
    pub defined_in: String,
}

#[derive(Serialize)]
pub struct Reason {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub defined_in: String,
}

#[derive(Serialize)]
pub struct Global {
    pub id: String,
    pub name: String,
    pub sides: Vec<String>,
    pub summary: String,
    pub description: String,
    pub params: Vec<Param>,
    pub returns: Vec<Return>,
    pub since: Option<String>,
    pub see: Vec<String>,
    pub examples: Vec<Example>,
    pub defined_in: String,
}

#[derive(Serialize)]
pub struct PageMember {
    pub id: String,
    pub name: String,
    /// `function` or `property`.
    pub kind: String,
    #[serde(rename = "type")]
    pub value_type: Option<String>,
    pub summary: String,
    pub description: String,
    pub params: Vec<Param>,
    pub since: Option<String>,
    pub see: Vec<String>,
    pub examples: Vec<Example>,
    pub defined_in: String,
}

#[derive(Serialize)]
pub struct CommandParam {
    pub name: String,
    /// `string`, `number`, `player`, `resource`, `boolean`, `text` (the rest of the line).
    #[serde(rename = "type")]
    pub kind: String,
    pub optional: bool,
    pub choices: Vec<String>,
    pub doc: String,
}

#[derive(Serialize)]
pub struct CommandOption {
    pub name: String,
    /// What follows `--name`, if it takes a value.
    pub value: Option<String>,
    pub doc: String,
}

#[derive(Serialize)]
pub struct Command {
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
    /// Where it can be run: `console`, `resource` (`Command.Run(line)`, with the ACE), `player`
    /// (`player:RunCommand(line)`, with the ACE).
    pub contexts: Vec<String>,
    /// The console's group (`help` lists it under), if a console command.
    pub group: Option<String>,
    pub summary: String,
    pub description: String,
    pub usage: String,
    pub params: Vec<CommandParam>,
    pub options: Vec<CommandOption>,
    /// The ACE object a resource or player needs to run it.
    pub ace: Option<String>,
    /// A console line that uses it, for the commands whose usage does not say enough.
    pub example: Option<String>,
    pub see: Vec<String>,
    pub defined_in: String,
}

#[derive(Serialize)]
pub struct Range {
    pub min: f64,
    pub max: f64,
    pub unit: Option<String>,
}

/// A key of server.toml: one of the server's settings, or one the reader keeps itself.
#[derive(Serialize)]
pub struct Setting {
    pub id: String,
    /// The console's name; the path in the file (`network.listen`) for a key it has none for.
    pub name: String,
    /// Where server.toml has it: the table (nested ones joined by dots; empty for the file's
    /// root) and the key.
    pub table: String,
    pub key: String,
    pub summary: String,
    pub description: String,
    /// `number`, `whole`, `switch`, `text`, `list`, `points` or `table`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The TOML type: `boolean`, `integer`, `number`, `string`, `array` or `table`.
    pub file_type: String,
    pub takes: String,
    pub range: Option<Range>,
    /// As the file writes it.
    pub default: Option<String>,
    /// Whether the console changes it while the server runs.
    pub live: bool,
    /// Read from secrets.toml only.
    pub secret: bool,
    /// Resources read it with `Server.GetSetting`.
    pub convar: bool,
    /// Lines for the file it is in, its table's line among them.
    pub example: String,
    /// A console line that changes it, when it is live.
    pub console_example: Option<String>,
    pub see: Vec<String>,
    pub defined_in: String,
}

#[derive(Serialize)]
pub struct Convar {
    pub id: String,
    pub name: String,
    pub summary: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub default: Option<String>,
    pub setting: String,
}

#[derive(Serialize)]
pub struct ManifestKey {
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
    /// `read`: every key the reference lists is read; any other is an error.
    pub status: String,
    pub summary: String,
    pub description: String,
    pub takes: String,
    pub example: Option<String>,
    pub see: Vec<String>,
    pub defined_in: String,
}

#[derive(Serialize)]
pub struct Ace {
    pub id: String,
    /// The object: `command`, `command.kick`.
    pub object: String,
    pub summary: String,
    /// Principals every server allows it (`add_ace` lines it starts with).
    pub allowed_by_default: Vec<String>,
    /// The command it guards, if one.
    pub command: Option<String>,
}

#[derive(Serialize)]
pub struct Principal {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub defined_in: String,
}

#[derive(Serialize)]
pub struct Natives {
    pub source: &'static str,
    pub count: usize,
    /// Natives that run: named and not refused.
    pub callable: usize,
    /// The rule for `fully_documented`.
    pub fully_documented_rule: &'static str,
    pub fully_documented: usize,
    /// Spellings that once named a native and are refused now.
    pub refused_names: Vec<RefusedName>,
    /// The lists of values and flags its parameters take.
    pub value_lists: Vec<ValueList>,
    pub entries: Vec<Native>,
}

#[derive(Serialize)]
pub struct RefusedName {
    pub name: String,
    /// The native's real name.
    pub is: String,
}

#[derive(Serialize)]
pub struct NativeParam {
    pub name: String,
    /// As the table writes it: `Ped`, `BOOL`, `Any*`.
    #[serde(rename = "type")]
    pub kind: String,
    /// For a pointer whose buffer the table lays out: what to give, in a sentence
    /// (`romevi_natives::Layout`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buffer: Option<String>,
    /// Whether it takes a handle as a GUID's address (a weapon's GUID).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub guid: bool,
    /// The list its values or flags are in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<ValueUse>,
    /// What the game's own scripts give it, for one whose list is not known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seen: Option<SeenValues>,
}

/// A list of values or flags natives' parameters take
/// (`crates/romevi-natives/data/natives/value-lists.tsv` and `values.tsv`).
#[derive(Serialize)]
pub struct ValueList {
    pub id: String,
    pub title: String,
    /// `values`: a parameter takes one of the numbers; `flags`: the numbers are the bits of a
    /// mask; `names`: it takes the name.
    pub kind: String,
    pub about: String,
    /// A line of Lua, `{value}` for one of its values and `{combined}` for two flags together.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
    /// The script API's members that take its values, by id.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    pub values: Vec<ListValue>,
}

#[derive(Serialize)]
pub struct ListValue {
    pub value: i64,
    /// None for a value the game has and whose meaning is not known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// How the name is known: `proven` or `concluded`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sure: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meaning: Option<String>,
}

/// Which [`ValueList`] a parameter takes.
#[derive(Serialize)]
pub struct ValueUse {
    pub list: String,
    /// How it is known that the parameter takes this list: `proven` or `concluded`.
    pub sure: String,
}

/// The numbers the game's own scripts give a parameter, the most used first.
#[derive(Serialize)]
pub struct SeenValues {
    /// `values` or `flags`.
    pub kind: String,
    pub values: Vec<i64>,
}

/// The fields of a struct one of a native's parameters reads or fills
/// (`crates/romevi-natives/data/natives/structs.toml`).
#[derive(Serialize, serde::Deserialize, Clone)]
pub struct StructFields {
    pub parameter: String,
    pub fields: Vec<StructField>,
}

#[derive(Serialize, serde::Deserialize, Clone)]
pub struct StructField {
    /// From the struct's start, the class header included.
    pub offset: u32,
    /// `Native.Struct`'s kind, or `pointer` for a field that stays empty.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The class hash this field belongs to, for a native that switches on the class.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Serialize)]
pub struct Native {
    pub id: String,
    pub name: String,
    pub namespace: String,
    /// The scripting API's domain: `Native.<domain>.<name>` (the namespace, its first letter
    /// upper case and the rest lower case).
    pub domain: String,
    /// `0x` and 16 hex digits.
    pub hash: String,
    pub params: Vec<NativeParam>,
    pub returns: String,
    /// The source's own word for how the name is known.
    pub confidence: String,
    pub aliases: Vec<String>,
    /// Why a resource's call never runs (`crash`: it is not available; `framework`: only ROME
    /// VI's framework calls it; `unnamed`), or none.
    pub refused: Option<String>,
    /// What a resource may give it, in a sentence, for the natives that have a rule: the least
    /// or most value of its limited parameters (`romevi_natives::all_limits`), or only the
    /// player's own person (`romevi_natives::OWN_PED_ONLY`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<String>,
    /// The structs its parameters take, field by field.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub structs: Vec<StructFields>,
    pub fully_documented: bool,
    /// The page of `docs/natives` that lists it.
    pub docs_page: String,
    pub examples: Vec<Example>,
}
