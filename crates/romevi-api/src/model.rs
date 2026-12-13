//! `docs/api/romevi-api.json`: what the documentation site, the MCP server and the editor
//! extension read. `docs/api/romevi-api.schema.json` describes it; raise [`SCHEMA_VERSION`]
//! when a field changes meaning or goes away (adding one does not need it).
use crate::docs::{Example, Field, Param, Return};
use serde::Serialize;
use std::collections::BTreeMap;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Serialize)]
pub struct Api {
    pub schema_version: u32,
    /// How to make it again.
    pub generated_by: &'static str,
    /// The session protocol this server speaks.
    pub protocol: String,
    /// The game build the natives are of.
    pub game_build: String,
    /// What each kind of id names: `ref:function/` and the rest.
    pub id_kinds: BTreeMap<&'static str, &'static str>,
    pub counts: BTreeMap<&'static str, usize>,
    pub functions: Vec<Function>,
    pub classes: Vec<Class>,
    pub events: Vec<Event>,
    pub commands: Vec<Command>,
    pub settings: Vec<Setting>,
    pub convars: Vec<Convar>,
    pub manifest: Vec<ManifestKey>,
    pub aces: Vec<Ace>,
    pub principals: Vec<Principal>,
    pub natives: Natives,
}

#[derive(Serialize)]
pub struct Function {
    pub id: String,
    pub name: String,
    /// `function`, `method`, `table`, `callable`, `variable`.
    pub kind: String,
    /// `server` (server scripts), `ingame` (in-game functions), `legacy` (legacy client
    /// scripts).
    pub sides: Vec<String>,
    pub summary: String,
    pub description: String,
    pub params: Vec<Param>,
    pub returns: Vec<Return>,
    pub overloads: Vec<String>,
    /// A variable's type.
    #[serde(rename = "type")]
    pub value_type: Option<String>,
    pub since: Option<String>,
    pub see: Vec<String>,
    pub examples: Vec<Example>,
    /// The doc file that describes it.
    pub defined_in: String,
    /// The LuaLS definition the doc file gives, when the generated one cannot say it.
    #[serde(skip)]
    pub luals_override: Option<String>,
}

#[derive(Serialize)]
pub struct Class {
    pub id: String,
    pub name: String,
    pub sides: Vec<String>,
    pub summary: String,
    pub description: String,
    pub fields: Vec<Param>,
    /// The ids of its methods.
    pub methods: Vec<String>,
    pub defined_in: String,
    #[serde(skip)]
    pub luals: Option<String>,
}

#[derive(Serialize)]
pub struct Event {
    pub id: String,
    pub name: String,
    /// `resources`, `game` or `internal`.
    pub audience: String,
    pub summary: String,
    pub description: String,
    /// What `source` is in a handler.
    pub source: String,
    pub args: Vec<Param>,
    pub fields: Vec<Field>,
    pub cancellable: bool,
    pub since: Option<String>,
    pub see: Vec<String>,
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
    /// Where it can be written: `server.cfg` (and the files it `exec`s), `console`,
    /// `resource` (`ExecuteCommand(line)`, with the ACE), `player` (`ExecuteCommand(line,
    /// player)`, with the ACE).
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
    /// `active`, `ignored` (skipped with a note) or `refused`.
    pub status: String,
    pub default: Option<String>,
    /// Whether a change takes effect while the server runs, and through which command.
    pub live: bool,
    pub console: Option<String>,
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

#[derive(Serialize)]
pub struct Setting {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub description: String,
    /// `number`, `whole`, `switch` (on/off), `text`.
    #[serde(rename = "type")]
    pub kind: String,
    pub takes: String,
    pub range: Option<Range>,
    pub default: Option<String>,
    pub live: bool,
    pub console: Option<String>,
    /// Resources read it with `GetConvar`.
    pub convar: bool,
    pub status: String,
    pub example: String,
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
    /// `read`, `ignored` (silently) or `ignored-with-note` (a warning saying why).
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
}

#[derive(Serialize)]
pub struct Native {
    pub id: String,
    pub name: String,
    pub namespace: String,
    /// `0x` and 16 hex digits.
    pub hash: String,
    pub params: Vec<NativeParam>,
    pub returns: String,
    /// The source's own word for how the name is known.
    pub confidence: String,
    pub aliases: Vec<String>,
    /// FiveM's spelling (`SetEntityHealth`), which works too.
    pub pascal_name: Option<String>,
    /// Why it never runs (`crash`: it crashes the game; `unnamed`), or none.
    pub refused: Option<String>,
    pub fully_documented: bool,
    /// The page of `docs/natives` that lists it.
    pub docs_page: String,
    pub examples: Vec<Example>,
}
