//! The hand-written part of the reference: `*.api.toml` files beside the code they describe,
//! and `*.examples.toml` files of examples keyed by id. Everything a file says is checked
//! against the code (`build.rs`); what the code says on its own (names, ranges, defaults,
//! console commands, natives) is never written here.
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// One `*.api.toml` file. Each list is optional.
///
/// Two APIs live here while the old one is moved over (docs/design/SCRIPT-API.md, section 11):
/// the classes and groups (`[[class]]`, `[[extend]]`, `[[shape]]`, `[[reason]]`, `[[global]]`,
/// `[[page]]`), and the old flat globals (`[[function]]`, `[[old_class]]`), which go when the old
/// API is deleted.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocFile {
    /// A class, a group or a value type of the API (`Player`, `Thread`, `Vector3`).
    #[serde(default)]
    pub class: Vec<Class>,
    /// Members added to a class described in another file, beside the code that makes them.
    #[serde(default)]
    pub extend: Vec<Extend>,
    /// A plain table with named fields: what a hook hands over, an options table.
    #[serde(default)]
    pub shape: Vec<Shape>,
    /// The fixed words a method gives as `false, reason`.
    #[serde(default)]
    pub reason: Vec<Reason>,
    /// Lua's own names whose behaviour ROME VI defines (`print`, `require`).
    #[serde(default)]
    pub global: Vec<Global>,
    /// The members of a page's JavaScript object `Nui`.
    #[serde(default)]
    pub page: Vec<PageMember>,
    /// A global of the old API.
    #[serde(default)]
    pub function: Vec<Function>,
    /// A type of value of the old API (`vector3`, the old `Promise`).
    #[serde(default)]
    pub old_class: Vec<OldClass>,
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
    /// A page example's JavaScript, beside its server script.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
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

/// A type of value of the old API: a handle with methods, or a vector.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OldClass {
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

/// `[[class]]`: a class (objects: `Player`), a group (functions only: `Thread`) or a value type
/// (`Vector3`). Its members are tables of their own: `[[class.function]]` (called with a dot:
/// `Player.Get(id)`), `[[class.method]]` (with a colon on an object: `player:Spawn(...)`),
/// `[[class.property]]` (a fact of an object, or of a group: `player.Name`, `Resource.Name`) and
/// `[[class.hook]]` (`Player.OnDied(fn)`). `[class.call]` describes calling the class itself
/// (`Vector3(x, y, z)`), and `operators` a value type's arithmetic.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Class {
    pub name: String,
    /// `class`, `group` or `value`.
    pub kind: String,
    /// Where it exists: `server` (server scripts), `ingame` (in-game functions).
    #[serde(default = "server")]
    pub sides: Vec<String>,
    pub summary: String,
    #[serde(default)]
    pub description: String,
    /// The class it builds on: its objects have that class's methods and properties too.
    #[serde(default)]
    pub extends: Option<String>,
    #[serde(default)]
    pub call: Option<Member>,
    #[serde(default)]
    pub operators: Vec<Operator>,
    #[serde(default)]
    pub property: Vec<Property>,
    #[serde(default)]
    pub function: Vec<Member>,
    #[serde(default)]
    pub method: Vec<Member>,
    #[serde(default)]
    pub hook: Vec<Hook>,
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub see: Vec<String>,
}

/// `[[extend]]`: members of a class described in another file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extend {
    pub class: String,
    #[serde(default)]
    pub property: Vec<Property>,
    #[serde(default)]
    pub function: Vec<Member>,
    #[serde(default)]
    pub method: Vec<Member>,
    #[serde(default)]
    pub hook: Vec<Hook>,
}

/// A function, a method, or the call of a class.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    /// `Get`, `SetHealth`; empty for a `[class.call]`.
    #[serde(default)]
    pub name: String,
    /// Only on this side (`server` or `ingame`); on every side of its class when left out.
    #[serde(default)]
    pub side: Option<String>,
    pub summary: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub params: Vec<Param>,
    #[serde(default)]
    pub returns: Vec<Return>,
    /// The reason words it can give with `false`.
    #[serde(default)]
    pub reasons: Vec<String>,
    /// It needs a thread: it waits.
    #[serde(default)]
    pub waits: bool,
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub see: Vec<String>,
}

/// A property: a fact of an object (`player.Name`) or of a group (`Resource.Name`), read
/// without parentheses and never assigned.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Property {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub side: Option<String>,
    pub summary: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub see: Vec<String>,
}

/// A hook: `Class.OnSomething(fn)` registers `fn`, which gets `args`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hook {
    pub name: String,
    /// What the handler gets.
    #[serde(default)]
    pub args: Vec<Param>,
    /// A question: a handler that returns `false` refuses. Every hook says.
    #[serde(default)]
    pub asks: Option<bool>,
    /// Other arguments of the registering call, before the handler (`Key.OnPressed(key, fn)`).
    #[serde(default)]
    pub params: Vec<Param>,
    #[serde(default)]
    pub side: Option<String>,
    pub summary: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub see: Vec<String>,
}

/// `operators = [{ op = "add", with = "Vector3", returns = "Vector3" }]`: LuaLS's operator names
/// (`add`, `sub`, `mul`, `div`, `unm`).
#[derive(Clone, Debug, Deserialize, serde::Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Operator {
    pub op: String,
    /// The other operand's type; none for `unm`.
    #[serde(default)]
    pub with: Option<String>,
    pub returns: String,
}

/// `[[shape]]`: a plain table with named fields.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub name: String,
    pub summary: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub fields: Vec<Field>,
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub see: Vec<String>,
}

/// `[[reason]]`: one word a method gives as `false, reason`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reason {
    pub name: String,
    pub summary: String,
}

/// `[[global]]`: one of Lua's own names whose behaviour ROME VI defines.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Global {
    pub name: String,
    #[serde(default = "server")]
    pub sides: Vec<String>,
    pub summary: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub params: Vec<Param>,
    #[serde(default)]
    pub returns: Vec<Return>,
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub see: Vec<String>,
}

/// `[[page]]`: a member of the page's JavaScript object `Nui`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageMember {
    pub name: String,
    /// `function` or `property`.
    #[serde(default = "function")]
    pub kind: String,
    /// A TypeScript type: the property's, or the function's result.
    #[serde(rename = "type", default)]
    pub value_type: Option<String>,
    pub summary: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub params: Vec<Param>,
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub see: Vec<String>,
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
