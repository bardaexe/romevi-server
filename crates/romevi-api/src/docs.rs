//! The hand-written part of the reference: `*.api.toml` files beside the code they describe,
//! and `*.examples.toml` files of examples keyed by id. Everything a file says is checked
//! against the code (`build.rs`); what the code says on its own (names, ranges, defaults,
//! console commands, natives) is never written here.
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// One `*.api.toml` file. Each list is optional.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocFile {
    #[serde(default)]
    pub function: Vec<Function>,
    #[serde(default)]
    pub class: Vec<Class>,
    #[serde(default)]
    pub event: Vec<Event>,
    /// Names in the code that look like events and are not (an in-game function's name).
    #[serde(default)]
    pub not_event: Vec<NotEvent>,
    #[serde(default)]
    pub directive: Vec<Directive>,
    #[serde(default)]
    pub setting: Vec<Setting>,
    #[serde(default)]
    pub manifest: Vec<ManifestKey>,
    #[serde(default)]
    pub principal: Vec<Principal>,
    /// Notes on console commands, whose names, arguments and help come from the code.
    #[serde(default)]
    pub command: Vec<CommandNote>,
}

#[derive(Clone, Debug, Default, Deserialize, serde::Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Param {
    pub name: String,
    /// A LuaLS type: `integer`, `number`, `string`, `boolean`, `table`, `vector3`,
    /// `fun(data: table)`, unions with `|`.
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub optional: bool,
    /// `...`: any number of these.
    #[serde(default)]
    pub variadic: bool,
    #[serde(default)]
    pub doc: String,
}

#[derive(Clone, Debug, Default, Deserialize, serde::Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Return {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    pub doc: String,
}

#[derive(Clone, Debug, Deserialize, serde::Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Example {
    pub title: String,
    pub lua: String,
}

/// A Lua global (or member, or method) one or more places give scripts.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Function {
    /// `SpawnPlayer`, `Citizen.Wait`, `Task:await`.
    pub name: String,
    /// Where scripts find it: `server`, `ingame`, `legacy`. Default: `server`.
    #[serde(default = "server")]
    pub sides: Vec<String>,
    /// `function` (default), `table`, `callable` (a table called as a function), `variable`.
    #[serde(default = "function")]
    pub kind: String,
    pub summary: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub params: Vec<Param>,
    #[serde(default)]
    pub returns: Vec<Return>,
    /// Other ways to call it, as LuaLS `fun(...)` types.
    #[serde(default)]
    pub overloads: Vec<String>,
    /// For a `variable`: its type.
    #[serde(default, rename = "type")]
    pub kind_of_value: Option<String>,
    /// Set while scripts run, not installed (`source`): not among a sandbox's globals.
    #[serde(default)]
    pub dynamic: bool,
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub see: Vec<String>,
    #[serde(default)]
    pub examples: Vec<Example>,
    /// The LuaLS definition, when the generated one cannot say it.
    #[serde(default)]
    pub luals: Option<String>,
}

fn server() -> Vec<String> {
    vec!["server".into()]
}

fn function() -> String {
    "function".into()
}

/// A type scripts get values of: a handle with methods, or a vector.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Class {
    pub name: String,
    #[serde(default = "server")]
    pub sides: Vec<String>,
    pub summary: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub fields: Vec<Param>,
    /// LuaLS lines inside the class (`---@operator add(vector3): vector3`).
    #[serde(default)]
    pub luals: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, serde::Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub doc: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub name: String,
    pub summary: String,
    #[serde(default)]
    pub description: String,
    /// `resources` (handlers in server scripts hear it), `game` (the server tells players'
    /// games; legacy client scripts may hear it) or `internal` (between the game and the
    /// server: not for scripts).
    #[serde(default = "resources")]
    pub audience: String,
    /// What `source` is in a handler.
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub args: Vec<Param>,
    /// The fields of the one table argument most events carry.
    #[serde(default)]
    pub fields: Vec<Field>,
    /// A handler may refuse what it announces with `CancelEvent()`.
    #[serde(default)]
    pub cancellable: bool,
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub see: Vec<String>,
}

fn resources() -> String {
    "resources".into()
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotEvent {
    pub name: String,
    pub why: String,
}

/// A server.cfg line other than `set` (which is [`Setting`]).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Directive {
    pub name: String,
    pub summary: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub args: Vec<Param>,
    #[serde(default)]
    pub default: Option<String>,
    /// The console command that changes it while the server runs, if not itself.
    #[serde(default)]
    pub console: Option<String>,
    /// `active`, `ignored` (skipped with a note) or `refused`.
    #[serde(default = "active")]
    pub status: String,
    /// A line server.cfg takes (checked), unless `check = false`.
    pub example: String,
    #[serde(default = "yes")]
    pub check: bool,
    #[serde(default)]
    pub see: Vec<String>,
}

fn active() -> String {
    "active".into()
}

fn yes() -> bool {
    true
}

/// `set <name> <value>`: one of the server's own settings.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub name: String,
    pub summary: String,
    #[serde(default)]
    pub description: String,
    /// What it takes, for settings whose range the code does not list.
    #[serde(default)]
    pub takes: Option<String>,
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default)]
    pub console: Option<String>,
    #[serde(default = "active")]
    pub status: String,
    /// The value in a checked `set <name> "<value>"` line.
    pub example: String,
    #[serde(default)]
    pub see: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestKey {
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub summary: String,
    #[serde(default)]
    pub description: String,
    /// `string`, `list`, `yes/no`.
    pub takes: String,
    pub example: String,
    #[serde(default)]
    pub see: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Principal {
    /// `group.admin`, `player.<id>`.
    pub name: String,
    pub summary: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandNote {
    pub name: String,
    pub description: String,
}

/// A documentation file and what it says.
pub struct Loaded {
    /// From the workspace's root, with `/`.
    pub path: String,
    pub doc: DocFile,
}

/// Examples by id: `[["ref:native/SET_ENTITY_HEALTH"]]` tables of `title` and `lua`.
pub struct LoadedExamples {
    pub path: String,
    pub examples: Vec<(String, Example)>,
}

/// Every file under `dir` whose name ends with `suffix`, in a stable order; `target` and
/// dot-folders are skipped.
pub fn find(dir: &Path, suffix: &str, found: &mut Vec<PathBuf>) -> anyhow::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            if name != "target" && !name.starts_with('.') {
                find(&path, suffix, found)?;
            }
        } else if name.ends_with(suffix) {
            found.push(path);
        }
    }
    Ok(())
}

pub fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Every `*.api.toml` under `crates/`.
pub fn load(root: &Path) -> anyhow::Result<Vec<Loaded>> {
    let mut paths = Vec::new();
    find(&root.join("crates"), ".api.toml", &mut paths)?;
    paths
        .into_iter()
        .map(|path| {
            // Git may check text out with CRLF line ends: the reference is the same either way.
            let text = std::fs::read_to_string(&path)?.replace("\r\n", "\n");
            let doc = toml::from_str(&text)
                .map_err(|error| anyhow::anyhow!("{}: {error}", relative(root, &path)))?;
            Ok(Loaded {
                path: relative(root, &path),
                doc,
            })
        })
        .collect()
}

/// Every `*.examples.toml` under `crates/`.
pub fn load_examples(root: &Path) -> anyhow::Result<Vec<LoadedExamples>> {
    let mut paths = Vec::new();
    find(&root.join("crates"), ".examples.toml", &mut paths)?;
    paths
        .into_iter()
        .map(|path| {
            // Git may check text out with CRLF line ends: the reference is the same either way.
            let text = std::fs::read_to_string(&path)?.replace("\r\n", "\n");
            let table: toml::Table = toml::from_str(&text)
                .map_err(|error| anyhow::anyhow!("{}: {error}", relative(root, &path)))?;
            let mut examples = Vec::new();
            for (id, value) in table {
                let list: Vec<Example> = value.try_into().map_err(|error| {
                    anyhow::anyhow!(
                        "{}: `{id}` is a list of {{ title, lua }}: {error}",
                        relative(root, &path)
                    )
                })?;
                examples.extend(list.into_iter().map(|example| (id.clone(), example)));
            }
            Ok(LoadedExamples {
                path: relative(root, &path),
                examples,
            })
        })
        .collect()
}
