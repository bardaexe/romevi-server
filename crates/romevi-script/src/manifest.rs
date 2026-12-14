//! `manifest.lua`: the files and dependencies of a resource, in FiveM's `fxmanifest.lua` words.
use crate::sandbox::Sandbox;
use romevi_session::resource::{check_name, check_path, ui};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fmt,
    sync::{Arc, Mutex},
};

/// The file every resource has.
pub const FILE: &str = "manifest.lua";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Manifest {
    pub client_scripts: Vec<String>,
    pub server_scripts: Vec<String>,
    pub shared_scripts: Vec<String>,
    pub files: Vec<String>,
    pub dependencies: Vec<String>,
    /// `legacy_client_scripts 'yes'`: the resource ships scripts that run in each player's
    /// game, as on FiveM. Compatibility only: ROME VI resources run on the server. Without
    /// it a manifest that lists client scripts is refused, and nothing but the resource's
    /// page is sent to players.
    #[serde(default)]
    pub legacy_client_scripts: bool,
    /// The resource's page (NUI): an HTML file shown over the player's game.
    #[serde(default)]
    pub ui_page: Option<String>,
    /// What the page may load: every `files` entry of a resource with `ui_page`, patterns
    /// (`ui/**/*`) included. The server expands them against the folder.
    #[serde(default)]
    pub ui_files: Vec<String>,
    /// The sites on the web the page may reach (`ui_sites { 'https://cdn.example.com' }`).
    /// None: it reaches nothing but its own files.
    #[serde(default)]
    pub ui_sites: Vec<String>,
    /// Lines that were read but do nothing here (`ui_page`, an unknown key...), each saying
    /// where and why: worth a warning, not a refusal.
    #[serde(default, skip)]
    pub notes: Vec<String>,
}

/// Why a manifest cannot be used: the line, when known, and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestError {
    pub line: Option<usize>,
    pub message: String,
}

impl ManifestError {
    fn new(line: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
        }
    }
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "{FILE} line {line}: {}", self.message),
            None => write!(f, "{FILE}: {}", self.message),
        }
    }
}

impl std::error::Error for ManifestError {}

/// The lists a manifest fills, each with its singular form (`client_script 'a.lua'`).
/// `scripts` is the scripting API's word for the server scripts; `server_scripts` and
/// `shared_scripts` stay beside it until phase 6 of the new API removes them.
const LISTS: [(&str, &str); 6] = [
    ("client_scripts", "client_script"),
    ("scripts", "script"),
    ("server_scripts", "server_script"),
    ("shared_scripts", "shared_script"),
    ("files", "file"),
    ("dependencies", "dependency"),
];

/// FiveM manifest keys that change nothing here: read and ignored without a word.
const QUIET: [&str; 14] = [
    "fx_version",
    "game",
    "games",
    "author",
    "description",
    "version",
    "name",
    "repository",
    "lua54",
    "use_fxv2_oal",
    "use_experimental_fxv2_oal",
    "rdr3_warning",
    "node_version",
    "convar_category",
];

/// FiveM manifest keys that mean something ROME VI does not do: ignored, with why.
const UNSUPPORTED: [(&[&str], &str); 6] = [
    (
        &[
            "loadscreen",
            "loadscreen_manual_shutdown",
            "loadscreen_cursor",
        ],
        "ROME VI has no loading-screen pages; show a page with `ui_page` once the player is in",
    ),
    (
        &[
            "data_file",
            "this_is_a_map",
            "replace_level_meta",
            "before_level_meta",
            "after_level_meta",
        ],
        "ROME VI does not stream game data files or maps",
    ),
    (
        &["export", "exports", "server_export", "server_exports"],
        "exports are registered from scripts with `exports('name', function)`",
    ),
    (
        &["provide", "provides"],
        "a resource cannot stand in for another; depend on the real name",
    ),
    (
        &["escrow_ignore", "dependency_escrow"],
        "escrow (encrypted) resources cannot run here",
    ),
    (
        &[
            "server_only",
            "clr_disable_task_scheduler",
            "disable_lazy_natives",
        ],
        "it has no meaning in ROME VI",
    ),
];

fn unsupported(key: &str) -> Option<&'static str> {
    UNSUPPORTED
        .iter()
        .find(|(keys, _)| keys.contains(&key))
        .map(|(_, why)| *why)
}

/// The keys a manifest reads, the FiveM keys it skips without a word, and those it skips with
/// a note (the key and why).
pub type Keys = (
    Vec<String>,
    Vec<&'static str>,
    Vec<(&'static str, &'static str)>,
);

/// What a manifest does with each key, for the API reference (`crates/romevi-api`).
#[doc(hidden)]
pub fn keys() -> mlua::Result<Keys> {
    let vm = Sandbox::new()?;
    let before = crate::surface::list(&vm.lua)?;
    Manifest::install(&vm, &Arc::new(Mutex::new(Reading::default())))?;
    let read = crate::surface::list(&vm.lua)?
        .into_iter()
        .filter(|global| global.kind == "function" && !before.contains(global))
        .map(|global| global.name)
        .collect();
    let skipped = UNSUPPORTED
        .iter()
        .flat_map(|(keys, why)| keys.iter().map(move |key| (*key, *why)))
        .collect();
    Ok((read, QUIET.to_vec(), skipped))
}

/// The manifest key that lets a resource ship client scripts.
pub const LEGACY: &str = "legacy_client_scripts";

/// What a manifest with client scripts and no [`LEGACY`] line is told.
fn client_scripts_refused(script: &str) -> String {
    format!(
        "`client_scripts` lists `{script}`, but ROME VI resources have no client scripts: a \
         resource runs on the server, which tells each player's game what to do (game natives \
         with `InvokeNative(player, ...)`, pages with `SendNUIMessage(player, ...)`, what must \
         run every frame with in-game functions). Move the script's work to a server script \
         (docs/PORTING.md shows how). To run it in players' games as FiveM does meanwhile, add \
         `{LEGACY} 'yes'` to the manifest (compatibility mode)"
    )
}

#[derive(Default)]
struct Reading {
    /// `legacy_client_scripts`, when the manifest says it.
    legacy: Option<bool>,
    /// The line of the first `client_scripts` entry.
    client_at: Option<usize>,
    lists: BTreeMap<&'static str, Vec<String>>,
    notes: Vec<String>,
    /// The first entry that cannot be used: the manifest stops there.
    failure: Option<ManifestError>,
    /// `ui_page`, and the line it is on.
    page: Option<(String, Option<usize>)>,
    /// Every `files` entry as written, for the page.
    ui_files: Vec<String>,
    /// `ui_sites`, checked, and the line of the first.
    sites: Vec<String>,
    sites_at: Option<usize>,
    /// The first `files` entry only a page may have (a pattern, an image...): refused at
    /// the end unless the manifest has `ui_page`.
    page_only: Option<ManifestError>,
}

/// The manifest line that called into Rust (level 1: the caller of this function).
fn line(lua: &mlua::Lua) -> Option<usize> {
    lua.inspect_stack(1, |debug| debug.current_line()).flatten()
}

fn note(line: Option<usize>, message: String) -> String {
    match line {
        Some(line) => format!("{FILE} line {line}: {message}"),
        None => format!("{FILE}: {message}"),
    }
}

/// The closest of `names` to a mistyped key, if one is near.
fn near<'a>(key: &str, names: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    names
        .into_iter()
        .map(|name| (distance(key, name), name))
        .filter(|(d, name)| *d <= 2.max(name.len() / 4))
        .min()
        .map(|(_, name)| name)
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(previous + usize::from(ca != *cb));
            previous = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// What a Lua value is, in a sentence.
fn kind(value: &mlua::Value) -> &'static str {
    match value {
        mlua::Value::Nil => "nothing (nil)",
        mlua::Value::Boolean(_) => "a boolean",
        mlua::Value::Integer(_) | mlua::Value::Number(_) => "a number",
        mlua::Value::Table(_) => "a table",
        mlua::Value::Function(_) => "a function",
        _ => "a value of another kind",
    }
}

/// One entry of a list, checked: why it cannot be used, if it cannot.
fn check(list: &str, value: &str) -> Result<(), String> {
    if list == "dependencies" {
        return check_name(value).map_err(|why| format!("in `dependencies`, {why}"));
    }
    check_path(value).map_err(|why| format!("in `{list}`, {why}"))
}

/// A `files` entry as a page's file or pattern (`ui/**/*.png`): looser than a script's path.
fn check_page_file(value: &str) -> Result<(), String> {
    let plain = value.replace('*', "x");
    if value.contains("***") || plain.is_empty() {
        return Err(format!(
            "in `files`, `{value}` is not a pattern ROME VI reads"
        ));
    }
    ui::check_path(&plain).map_err(|why| format!("in `files`, {why}"))
}

/// A Lua error from running the manifest, as a line and a message.
fn located(error: &mlua::Error) -> ManifestError {
    let text = match error {
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::RuntimeError(message) => message.clone(),
        mlua::Error::CallbackError { cause, .. } => return located(cause),
        mlua::Error::MemoryError(_) => {
            return ManifestError::new(None, "the manifest uses too much memory");
        }
        other => other.to_string(),
    };
    if text.contains("resource instruction limit") || text.contains("cannot Wait") {
        return ManifestError::new(
            None,
            "the manifest ran too long; it should only list files (a loop that never ends?)",
        );
    }
    // "manifest.lua:4: syntax error near 'is'"
    let prefix = format!("{FILE}:");
    if let Some(rest) = text.split_once(&prefix).map(|(_, rest)| rest)
        && let Some((number, message)) = rest.split_once(':')
        && let Ok(line) = number.trim().parse::<usize>()
    {
        let message = message.trim();
        let message = if matches!(error, mlua::Error::SyntaxError { .. }) {
            format!("this is not valid Lua: {message}")
        } else {
            message.to_owned()
        };
        return ManifestError::new(Some(line), message);
    }
    ManifestError::new(None, text)
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> Result<Self, ManifestError> {
        Self::read(bytes).map_err(|error| match error {
            Read::Manifest(error) => error,
            Read::Lua(error) => {
                ManifestError::new(None, format!("the manifest could not run: {error}"))
            }
        })
    }

    /// The keys a manifest reads: a function of the manifest's Lua for each.
    fn install(vm: &Sandbox, reading: &Arc<Mutex<Reading>>) -> mlua::Result<()> {
        for (name, singular) in LISTS {
            let reading = Arc::clone(reading);
            let function = vm.lua.create_function(move |lua, values: mlua::Value| {
                let at = line(lua);
                let mut reading = reading
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                let mut notes = Vec::new();
                let mut page_files = Vec::new();
                let mut page_only = None;
                let read = (|| {
                    let values = match values {
                        mlua::Value::String(value) => vec![value.to_string_lossy()],
                        mlua::Value::Table(values) => {
                            let mut list = Vec::new();
                            for (index, value) in
                                values.sequence_values::<mlua::Value>().enumerate()
                            {
                                match value.map_err(|error| error.to_string())? {
                                    mlua::Value::String(value) => {
                                        list.push(value.to_string_lossy())
                                    }
                                    other => {
                                        return Err(format!(
                                            "`{name}` entry {} is {}, not a quoted name",
                                            index + 1,
                                            kind(&other)
                                        ));
                                    }
                                }
                            }
                            list
                        }
                        other => {
                            return Err(format!(
                                "`{singular}` takes a quoted name ('{}') or a list ({{ 'a', 'b' }}), not {}",
                                if name == "dependencies" {
                                    "other"
                                } else {
                                    "file.lua"
                                },
                                kind(&other)
                            ));
                        }
                    };
                    if values.len() > 64 {
                        return Err(format!(
                            "`{name}` lists {} entries at once; at most 64",
                            values.len()
                        ));
                    }
                    let mut kept = Vec::new();
                    for value in values {
                        // FiveM's server and game requirements ('/server:5848', '/onesync').
                        if name == "dependencies" && value.starts_with('/') {
                            notes.push(note(
                                at,
                                format!(
                                    "dependency `{value}` is a FiveM server requirement; ignored"
                                ),
                            ));
                            continue;
                        }
                        if name == "files" {
                            // A page's files are checked as such; whether the manifest has
                            // a page is only known at its end.
                            check_page_file(&value)?;
                            page_files.push(value.clone());
                            if let Err(why) = check(name, &value) {
                                page_only.get_or_insert(ManifestError::new(at, why));
                                continue;
                            }
                        } else {
                            check(name, &value)?;
                        }
                        kept.push(value);
                    }
                    Ok(kept)
                })();
                reading.notes.append(&mut notes);
                reading.ui_files.append(&mut page_files);
                if reading.page_only.is_none() {
                    reading.page_only = page_only;
                }
                match read {
                    Ok(kept) => {
                        if name == "client_scripts"
                            && !kept.is_empty()
                            && reading.client_at.is_none()
                        {
                            reading.client_at = at;
                        }
                        reading.lists.entry(name).or_default().extend(kept);
                        Ok(())
                    }
                    Err(message) => {
                        let error = ManifestError::new(at, message);
                        let text = error.to_string();
                        reading.failure.get_or_insert(error);
                        Err(mlua::Error::runtime(text))
                    }
                }
            })?;
            vm.lua.globals().set(name, function.clone())?;
            vm.lua.globals().set(singular, function)?;
        }
        let legacy = Arc::clone(reading);
        vm.lua.globals().set(
            LEGACY,
            vm.lua.create_function(move |lua, value: mlua::Value| {
                let at = line(lua);
                let mut reading = legacy
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                let wanted = match &value {
                    mlua::Value::Boolean(yes) => Some(*yes),
                    mlua::Value::String(word) => match word.to_string_lossy().as_str() {
                        "yes" | "true" => Some(true),
                        "no" | "false" => Some(false),
                        _ => None,
                    },
                    _ => None,
                };
                match wanted {
                    Some(wanted) => {
                        reading.legacy = Some(wanted);
                        Ok(())
                    }
                    None => {
                        let error =
                            ManifestError::new(at, format!("`{LEGACY}` takes 'yes' or 'no'"));
                        let text = error.to_string();
                        reading.failure.get_or_insert(error);
                        Err(mlua::Error::runtime(text))
                    }
                }
            })?,
        )?;
        let page = Arc::clone(reading);
        vm.lua.globals().set(
            "ui_page",
            vm.lua.create_function(move |lua, value: mlua::Value| {
                let at = line(lua);
                let mut reading = page
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                let checked = match &value {
                    mlua::Value::String(path) => {
                        let path = path.to_string_lossy();
                        if path.contains("://") {
                            Err(format!(
                                "`ui_page` is `{path}`: a page on the web cannot be a \
                                 resource's page; ship the page's files with the resource"
                            ))
                        } else if reading.page.is_some() {
                            Err("`ui_page` is set twice; a resource has one page".to_owned())
                        } else {
                            ui::check_path(&path)
                                .map(|()| path)
                                .map_err(|why| format!("in `ui_page`, {why}"))
                        }
                    }
                    other => Err(format!(
                        "`ui_page` takes a quoted file name ('ui/index.html'), not {}",
                        kind(other)
                    )),
                };
                match checked {
                    Ok(path) => {
                        reading.page = Some((path, at));
                        Ok(())
                    }
                    Err(message) => {
                        let error = ManifestError::new(at, message);
                        let text = error.to_string();
                        reading.failure.get_or_insert(error);
                        Err(mlua::Error::runtime(text))
                    }
                }
            })?,
        )?;
        for name in ["ui_sites", "ui_site"] {
            let sites = Arc::clone(reading);
            vm.lua.globals().set(
                name,
                vm.lua.create_function(move |lua, value: mlua::Value| {
                    let at = line(lua);
                    let mut reading = sites
                        .lock()
                        .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                    let values = match value {
                        mlua::Value::String(site) => Ok(vec![site.to_string_lossy()]),
                        mlua::Value::Table(table) => table
                            .sequence_values::<mlua::Value>()
                            .map(|value| match value? {
                                mlua::Value::String(site) => Ok(site.to_string_lossy()),
                                other => Err(mlua::Error::runtime(format!(
                                    "`{name}` lists sites in quotes, not {}",
                                    kind(&other)
                                ))),
                            })
                            .collect::<mlua::Result<Vec<_>>>()
                            .map_err(|error| error.to_string()),
                        other => Err(format!(
                            "`{name}` takes sites in quotes ({{ 'https://cdn.example.com' }}), not {}",
                            kind(&other)
                        )),
                    };
                    let checked = values.and_then(|values| {
                        values
                            .iter()
                            .map(|site| ui::check_site(site).map_err(|why| format!("in `{name}`, {why}")))
                            .collect::<Result<Vec<_>, _>>()
                    });
                    let checked = checked.and_then(|sites| {
                        if reading.sites.len() + sites.len() > ui::MAX_SITES {
                            Err(format!("a page reaches at most {} sites", ui::MAX_SITES))
                        } else {
                            Ok(sites)
                        }
                    });
                    match checked {
                        Ok(sites) => {
                            if reading.sites_at.is_none() {
                                reading.sites_at = at;
                            }
                            for site in sites {
                                if !reading.sites.contains(&site) {
                                    reading.sites.push(site);
                                }
                            }
                            Ok(())
                        }
                        Err(message) => {
                            let error = ManifestError::new(at, message);
                            let text = error.to_string();
                            reading.failure.get_or_insert(error);
                            Err(mlua::Error::runtime(text))
                        }
                    }
                })?,
            )?;
        }
        Ok(())
    }

    fn read(bytes: &[u8]) -> Result<Self, Read> {
        let vm = Sandbox::new()?;
        let reading = Arc::new(Mutex::new(Reading::default()));
        Self::install(&vm, &reading)?;
        // Anything else a manifest says (fx_version, author, data_file 'X' 'y', ...)
        // is not ours to read: every unknown name is a call that does nothing and can be
        // chained. Those that mean something here, or look like a typo, get a note.
        let ignore: mlua::Function = vm
            .lua
            .load("local ignore; ignore = function() return ignore end; return ignore")
            .eval()?;
        let unknown = vm.lua.create_table()?;
        let notes = Arc::clone(&reading);
        unknown.set(
            "__index",
            vm.lua
                .create_function(move |lua, (_, key): (mlua::Value, mlua::Value)| {
                    let key = match key {
                        mlua::Value::String(key) => key.to_string_lossy(),
                        _ => return Ok(ignore.clone()),
                    };
                    if QUIET.contains(&key.as_str()) {
                        return Ok(ignore.clone());
                    }
                    let message = match unsupported(&key) {
                        Some(why) => format!("`{key}` is ignored: {why}"),
                        None => {
                            let names = LISTS
                                .iter()
                                .flat_map(|(plural, singular)| [*plural, *singular]);
                            match near(&key, names) {
                                Some(near) => {
                                    format!("unknown key `{key}` (did you mean `{near}`?); ignored")
                                }
                                None => format!("unknown key `{key}`; ignored"),
                            }
                        }
                    };
                    if let Ok(mut reading) = notes.lock()
                        && reading.notes.len() < 32
                    {
                        let at = line(lua);
                        reading.notes.push(note(at, message));
                    }
                    Ok(ignore.clone())
                })?,
        )?;
        vm.lua.globals().set_metatable(Some(unknown))?;
        let ran = vm.exec(bytes, &format!("@{FILE}"));
        let mut reading = reading
            .lock()
            .map_err(|error| mlua::Error::runtime(error.to_string()))?;
        if let Some(failure) = reading.failure.take() {
            return Err(Read::Manifest(failure));
        }
        if let Err(error) = ran {
            return Err(Read::Manifest(located(&error)));
        }
        let page = reading.page.take().map(|(page, _)| page);
        if page.is_none()
            && let Some(error) = reading.page_only.take()
        {
            return Err(Read::Manifest(error));
        }
        let ui_files = match page {
            Some(_) => std::mem::take(&mut reading.ui_files),
            None => Vec::new(),
        };
        let ui_sites = match page {
            Some(_) => std::mem::take(&mut reading.sites),
            None => {
                if !reading.sites.is_empty() {
                    let at = reading.sites_at;
                    reading.notes.push(note(
                        at,
                        "`ui_sites` does nothing without `ui_page`; ignored".to_owned(),
                    ));
                }
                Vec::new()
            }
        };
        let legacy = reading.legacy.unwrap_or(false);
        if !legacy
            && let Some(script) = reading
                .lists
                .get("client_scripts")
                .and_then(|scripts| scripts.first())
        {
            return Err(Read::Manifest(ManifestError::new(
                reading.client_at,
                client_scripts_refused(script),
            )));
        }
        let mut take = |name| reading.lists.remove(name).unwrap_or_default();
        let result = Self {
            legacy_client_scripts: legacy,
            ui_page: page,
            ui_files,
            ui_sites,
            client_scripts: take("client_scripts"),
            server_scripts: {
                let mut scripts = take("scripts");
                scripts.extend(take("server_scripts"));
                scripts
            },
            shared_scripts: take("shared_scripts"),
            files: take("files"),
            dependencies: take("dependencies"),
            notes: std::mem::take(&mut reading.notes),
        };
        let count = result.client_scripts.len()
            + result.server_scripts.len()
            + result.shared_scripts.len()
            + result.files.len();
        if count > 63 {
            return Err(Read::Manifest(ManifestError::new(
                None,
                format!(
                    "it lists {count} files; a resource has at most 63 (the manifest is the 64th)"
                ),
            )));
        }
        Ok(result)
    }

    /// The manifest players' games are sent: what runs there. Without
    /// `legacy_client_scripts` that is nothing but the page.
    pub fn client_manifest(&self) -> mlua::Result<Vec<u8>> {
        let mut manifest = String::new();
        if !self.legacy_client_scripts {
            if let Some(page) = &self.ui_page {
                manifest.push_str(&format!("ui_page '{}'\n", page.replace('\'', "\\'")));
            }
            return Ok(manifest.into_bytes());
        }
        manifest.push_str(&format!("{LEGACY} 'yes'\n"));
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
        if let Some(page) = &self.ui_page {
            manifest.push_str(&format!("ui_page '{}'\n", page.replace('\'', "\\'")));
        }
        Ok(manifest.into_bytes())
    }
}

enum Read {
    Manifest(ManifestError),
    Lua(mlua::Error),
}

impl From<mlua::Error> for Read {
    fn from(error: mlua::Error) -> Self {
        Self::Lua(error)
    }
}

#[cfg(test)]
mod tests {
    use super::Manifest;

    #[test]
    fn scripts_files_and_dependencies_are_read_in_the_order_written() {
        let source = br#"
            description 'A HUD that shows your health'
            author 'Ana'
            version '1.0.0'
            scripts { 'config.lua', 'server.lua' }
            script 'db.lua'
            files { 'data/items.json' }
            dependency 'base'
            dependencies { 'bank' }
        "#;
        let manifest = Manifest::parse(source).unwrap();
        assert!(manifest.ui_page.is_none() && manifest.ui_files.is_empty());
        assert!(!manifest.legacy_client_scripts && manifest.client_scripts.is_empty());
        assert_eq!(
            manifest.server_scripts,
            ["config.lua", "server.lua", "db.lua"]
        );
        assert_eq!(manifest.files, ["data/items.json"]);
        assert_eq!(manifest.dependencies, ["base", "bank"]);
        assert!(manifest.notes.is_empty(), "{:?}", manifest.notes);
        // Nothing but the page reaches players.
        let manifest =
            Manifest::parse(b"script 'server.lua'\nfile 'items.json'\nui_page 'ui/index.html'")
                .unwrap();
        assert_eq!(
            String::from_utf8(manifest.client_manifest().unwrap()).unwrap(),
            "ui_page 'ui/index.html'\n"
        );
    }

    // phase 6: delete with the old API
    #[test]
    fn reads_what_it_needs_and_ignores_the_rest() {
        let source = br#"
            fx_version 'cerulean'
            game 'gta5'
            author 'someone'
            lua54 'yes'
            data_file 'DLC_ITYP_REQUEST' 'stream/props.ytyp'
            games { 'gta5', 'rdr3' }
            client_script 'client.lua'
            legacy_client_scripts 'yes'
            server_scripts { 'server.lua', 'db.lua' }
            files { 'data/items.json' }
            dependency 'base'
        "#;
        let manifest = Manifest::parse(source).unwrap();
        assert!(manifest.ui_page.is_none() && manifest.ui_files.is_empty());
        assert!(manifest.legacy_client_scripts);
        assert_eq!(manifest.client_scripts, ["client.lua"]);
        assert_eq!(manifest.server_scripts, ["server.lua", "db.lua"]);
        assert_eq!(manifest.files, ["data/items.json"]);
        assert_eq!(manifest.dependencies, ["base"]);
    }

    #[test]
    fn a_page_reaches_the_sites_it_lists_and_only_https_ones() {
        let manifest = Manifest::parse(
            b"ui_page 'ui/index.html'\nfiles { 'ui/index.html' }\n\
              ui_sites { 'https://cdn.jsdelivr.net', 'https://Fonts.googleapis.com/' }\n\
              ui_site 'https://cdn.jsdelivr.net'",
        )
        .unwrap();
        assert_eq!(
            manifest.ui_sites,
            ["https://cdn.jsdelivr.net", "https://fonts.googleapis.com"]
        );
        let error = Manifest::parse(b"ui_page 'a.html'\nui_sites { 'http://example.com' }")
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("line 2") && error.contains("https only"),
            "{error}"
        );
        let error = Manifest::parse(b"ui_sites { 'https://127.0.0.1' }")
            .unwrap_err()
            .to_string();
        assert!(error.contains("digits"), "{error}");
        let manifest = Manifest::parse(b"ui_sites 'https://cdn.example.com'").unwrap();
        assert!(manifest.ui_sites.is_empty());
        assert!(
            manifest.notes[0].contains("without `ui_page`"),
            "{:?}",
            manifest.notes
        );
    }

    // phase 6: delete with the old API
    #[test]
    fn the_client_copy_lists_only_what_the_client_needs() {
        let manifest = Manifest::parse(
            b"server_script 'server.lua'\nclient_script 'client.lua'\nlegacy_client_scripts 'yes'",
        )
        .unwrap();
        let client = String::from_utf8(manifest.client_manifest().unwrap()).unwrap();
        assert!(client.contains("'client.lua'") && !client.contains("server.lua"));
        // The game runs a resource's scripts only when its manifest starts with this line
        // (`LEGACY_LINE` in romevi-script-loader).
        assert!(
            client.starts_with("legacy_client_scripts 'yes'\n"),
            "{client}"
        );
        let read = Manifest::parse(client.as_bytes()).unwrap();
        assert!(read.legacy_client_scripts);
        assert_eq!(read.client_scripts, ["client.lua"]);
    }

    // phase 6: delete with the old API
    #[test]
    fn client_scripts_need_the_legacy_setting_and_nothing_else_reaches_players() {
        // The way ROME VI resources are built: nothing for players but the page.
        let manifest = Manifest::parse(
            b"server_script 'server.lua'\nshared_script 'config.lua'\nfile 'items.json'\nui_page 'ui/index.html'",
        )
        .unwrap();
        assert!(!manifest.legacy_client_scripts);
        assert_eq!(manifest.shared_scripts, ["config.lua"]);
        assert_eq!(
            String::from_utf8(manifest.client_manifest().unwrap()).unwrap(),
            "ui_page 'ui/index.html'\n"
        );
        // A FiveM resource as it comes: refused, saying how ROME VI works and what to add.
        for source in [
            "fx_version 'cerulean'\n\nclient_scripts {\n  'client/main.lua',\n  'client/hud.lua',\n}\nserver_script 'server.lua'",
            "client_script 'client/main.lua'\nlegacy_client_scripts 'no'",
        ] {
            let error = Manifest::parse(source.as_bytes()).unwrap_err();
            let text = error.to_string();
            assert!(text.contains("`client/main.lua`"), "{text}");
            assert!(text.contains("runs on the server"), "{text}");
            assert!(text.contains("InvokeNative(player, ...)"), "{text}");
            assert!(text.contains("legacy_client_scripts 'yes'"), "{text}");
            assert!(text.contains("docs/PORTING.md"), "{text}");
        }
        assert!(
            Manifest::parse(b"fx_version 'cerulean'\n\nclient_scripts {\n  'a.lua',\n}")
                .unwrap_err()
                .to_string()
                .starts_with("manifest.lua line 3: ")
        );
        // The setting may come after the scripts, and says yes or no.
        for yes in ["'yes'", "'true'", "(true)"] {
            let source = format!("client_script 'client.lua'\nlegacy_client_scripts {yes}");
            assert!(
                Manifest::parse(source.as_bytes())
                    .unwrap()
                    .legacy_client_scripts
            );
        }
        assert_eq!(
            Manifest::parse(b"legacy_client_scripts 'maybe'")
                .unwrap_err()
                .to_string(),
            "manifest.lua line 1: `legacy_client_scripts` takes 'yes' or 'no'"
        );
    }

    #[test]
    fn refusals_name_the_line_and_what_is_wrong() {
        let error = |source: &str| Manifest::parse(source.as_bytes()).unwrap_err().to_string();
        assert_eq!(
            error("description 'x'\nscript 'server.lua'\nfiles {\n 'html/index.html',\n}"),
            "manifest.lua line 3: in `files`, `html/index.html` is not a .lua, .json or .txt file; \
             scripts and their data are only those. A page's files (HTML, CSS, JavaScript, \
             images, fonts) go in `files` of a resource with `ui_page`"
        );
        assert!(error("\n\nscript '@ox_lib/init.lua'").starts_with(
            "manifest.lua line 3: in `scripts`, `@ox_lib/init.lua` names another resource's file"
        ));
        // phase 6: delete with the old API (client scripts go as a whole)
        assert!(
            error("client_scripts { 'client/*.lua' }")
                .contains("line 1: in `client_scripts`, `client/*.lua` uses wildcards")
        );
        assert!(
            error("dependency 'PolyZone'")
                .contains("line 1: in `dependencies`, `PolyZone` has capital letters")
        );
        assert_eq!(
            error("script 'server.lua'\nthis is not lua"),
            "manifest.lua line 2: this is not valid Lua: syntax error near 'is'"
        );
        assert_eq!(
            error("scripts { 'a.lua', 42 }"),
            "manifest.lua line 1: `scripts` entry 2 is a number, not a quoted name"
        );
        assert!(error("while true do end").contains("ran too long"));
        assert!(error("error('nope')").starts_with("manifest.lua line 1: nope"));
    }

    #[test]
    fn a_page_takes_files_of_any_kind_and_patterns() {
        let manifest = Manifest::parse(
            b"files { 'ui/dist/**/*', 'ui/Logo Big.png', 'data/items.json' }\nui_page 'ui/dist/index.html'\nscript 'server.lua'",
        )
        .unwrap();
        assert_eq!(manifest.ui_page.as_deref(), Some("ui/dist/index.html"));
        assert_eq!(
            manifest.ui_files,
            ["ui/dist/**/*", "ui/Logo Big.png", "data/items.json"]
        );
        // Scripts' data stays what it was; the rest is only the page's.
        assert_eq!(manifest.files, ["data/items.json"]);
        let client = Manifest::parse(&manifest.client_manifest().unwrap()).unwrap();
        assert_eq!(client.ui_page.as_deref(), Some("ui/dist/index.html"));
        let error = |source: &str| Manifest::parse(source.as_bytes()).unwrap_err().to_string();
        assert!(
            error("files { 'ui/**/*' }")
                .starts_with("manifest.lua line 1: in `files`, `ui/**/*` uses wildcards")
        );
        assert!(error("ui_page 'https://example.com/'").contains("a page on the web"));
        assert!(
            error("ui_page 'a.html'\nui_page 'b.html'").contains("line 2: `ui_page` is set twice")
        );
        assert!(
            error("ui_page 'a.html'\nfiles { '../secret.html' }").contains("line 2: in `files`")
        );
        assert!(error("ui_page { 'a.html' }").contains("takes a quoted file name"));
    }

    // phase 6: delete with the old API
    #[test]
    fn ignored_lines_that_matter_are_noted_with_their_line() {
        let manifest = Manifest::parse(
            b"fx_version 'cerulean'\ngames { 'gta5' }\nloadscreen 'html/index.html'\nserver_scirpt 'x.lua'\ndependency '/server:5848'\nprovide 'mysql-async'",
        )
        .unwrap();
        assert_eq!(
            manifest.notes,
            [
                "manifest.lua line 3: `loadscreen` is ignored: ROME VI has no loading-screen pages; show a page with `ui_page` once the player is in",
                "manifest.lua line 4: unknown key `server_scirpt` (did you mean `server_script`?); ignored",
                "manifest.lua line 5: dependency `/server:5848` is a FiveM server requirement; ignored",
                "manifest.lua line 6: `provide` is ignored: a resource cannot stand in for another; depend on the real name",
            ]
        );
        assert!(manifest.server_scripts.is_empty() && manifest.dependencies.is_empty());
    }

    /// Every `manifest.lua` under the folder `MANIFEST_CORPUS` names, read as the server
    /// reads it: what `tools/convert-fivem.py` writes must be accepted.
    /// `MANIFEST_CORPUS=<folder> cargo test -p romevi-script manifests_of -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a folder of resources"]
    fn manifests_of_a_folder_of_resources_are_read() {
        let root = std::env::var_os("MANIFEST_CORPUS").expect("MANIFEST_CORPUS");
        let mut folders = vec![std::path::PathBuf::from(root)];
        let (mut read, mut legacy, mut pages) = (0, 0, 0);
        let mut refused = Vec::new();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.file_name().is_some_and(|name| name == "manifest.lua") {
                    match Manifest::parse(&std::fs::read(&path).unwrap()) {
                        Ok(manifest) => {
                            read += 1;
                            legacy += usize::from(manifest.legacy_client_scripts);
                            pages += usize::from(manifest.ui_page.is_some());
                        }
                        Err(error) => refused.push(format!("{}: {error}", path.display())),
                    }
                }
            }
        }
        println!("{read} manifests read ({legacy} legacy, {pages} with a page)");
        assert!(refused.is_empty(), "{refused:#?}");
    }
}
