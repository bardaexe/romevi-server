//! LuaLS definition files (`---@meta`) for the editor extension: one for each place scripts run,
//! and one for the natives.
use crate::model::{Api, Class, Function, Native};
use std::fmt::Write;

const KEYWORDS: [&str; 22] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

fn identifier(name: &str) -> String {
    let mut text: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if text.is_empty() || text.starts_with(|c: char| c.is_ascii_digit()) {
        text.insert(0, '_');
    }
    if KEYWORDS.contains(&text.as_str()) {
        text.push('_');
    }
    text
}

/// Without spaces at the ends of lines (a field or parameter without words leaves one).
fn tidy(out: String) -> String {
    let mut tidy: String = out
        .lines()
        .map(|line| format!("{}\n", line.trim_end()))
        .collect();
    if tidy.is_empty() {
        tidy.push('\n');
    }
    tidy
}

/// Text as `---` comment lines.
fn comment(out: &mut String, text: &str) {
    for line in text.trim().lines() {
        let _ = writeln!(out, "---{}", line.trim_end());
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn describe(out: &mut String, function: &Function) {
    comment(out, &function.summary);
    if !function.description.is_empty() {
        out.push_str("---\n");
        comment(out, &function.description);
    }
    for example in &function.examples {
        let _ = writeln!(out, "---\n---**{}**\n---```lua", one_line(&example.title));
        comment(out, &example.lua);
        out.push_str("---```\n");
    }
    if !function.see.is_empty() {
        let _ = writeln!(out, "---\n---See: {}", function.see.join(", "));
    }
}

fn signature(out: &mut String, function: &Function) -> String {
    let mut names = Vec::new();
    for param in &function.params {
        if param.variadic {
            let _ = writeln!(out, "---@param ... {} {}", param.kind, one_line(&param.doc));
            names.push("...".to_owned());
        } else {
            let name = identifier(&param.name);
            let _ = writeln!(
                out,
                "---@param {name}{} {} {}",
                if param.optional { "?" } else { "" },
                param.kind,
                one_line(&param.doc)
            );
            names.push(name);
        }
    }
    for value in &function.returns {
        let _ = writeln!(
            out,
            "---@return {}{} {}",
            value.kind,
            value
                .name
                .as_deref()
                .map(|n| format!(" {}", identifier(n)))
                .unwrap_or_default(),
            if value.doc.is_empty() {
                String::new()
            } else {
                format!("# {}", one_line(&value.doc))
            }
        );
    }
    for overload in &function.overloads {
        let _ = writeln!(out, "---@overload {overload}");
    }
    names.join(", ")
}

fn function(out: &mut String, function: &Function) {
    describe(out, function);
    if let Some(luals) = &function.luals_override {
        out.push_str(luals.trim_end());
        out.push_str("\n\n");
        return;
    }
    match function.kind.as_str() {
        "variable" => {
            let _ = writeln!(
                out,
                "---@type {}\n{} = nil\n",
                function.value_type.as_deref().unwrap_or("any"),
                function.name
            );
        }
        "table" => {
            let _ = writeln!(out, "{} = {{}}\n", function.name);
        }
        "callable" => {
            let args = signature(out, function);
            let _ = writeln!(
                out,
                "{} = setmetatable({{}}, {{ __call = function(_, {args}) end }})\n",
                function.name
            );
        }
        _ => {
            let args = signature(out, function);
            let _ = writeln!(
                out,
                "function {}({args}) end\n",
                method_on_table(&function.name)
            );
        }
    }
}

fn class(out: &mut String, class: &Class) {
    comment(out, &class.summary);
    if !class.description.is_empty() {
        out.push_str("---\n");
        comment(out, &class.description);
    }
    let _ = writeln!(out, "---@class {}", class.name);
    for field in &class.fields {
        let _ = writeln!(
            out,
            "---@field {}{} {} {}",
            field.name,
            if field.optional { "?" } else { "" },
            field.kind,
            one_line(&field.doc)
        );
    }
    if let Some(extra) = &class.luals {
        out.push_str(extra.trim_end());
        out.push('\n');
    }
    let _ = writeln!(out, "local {} = {{}}\n", class_table(&class.name));
}

/// The local table a class's methods hang on. It is not the class's own name: a global
/// function may have that name (`InGameFunction`, `vector3`), and a `local` of the same name
/// above it would hide the global from the language server.
fn class_table(class: &str) -> String {
    format!("{class}_class")
}

/// `Task:await` is defined on the class's table, `Task_class:await`.
fn method_on_table(name: &str) -> String {
    match name.split_once(':') {
        Some((class, method)) => format!("{}:{method}", class_table(class)),
        None => name.to_owned(),
    }
}

const SIDE_TITLES: [(&str, &str); 3] = [
    (
        "server",
        "Server scripts: what a ROME VI resource's `server_scripts` (and `shared_scripts`) find.",
    ),
    (
        "ingame",
        "In-game functions: what a function made with `InGameFunction` finds when it runs in a \
         player's game. Natives are in natives.lua.",
    ),
    (
        "legacy",
        "Legacy client scripts (`legacy_client_scripts 'yes'`): what a FiveM-style client script \
         finds in a player's game. Natives are in natives.lua.",
    ),
];

/// The definitions for scripts of `side` (`server`, `ingame`, `legacy`).
pub fn side(api: &Api, side: &str) -> String {
    let title = SIDE_TITLES
        .iter()
        .find(|(s, _)| *s == side)
        .map_or("", |(_, t)| *t);
    let mut out = format!(
        "---@meta romevi-{side}\n-- {title}\n-- Generated by `cargo run -p romevi-api` from the code and its *.api.toml files: do not edit.\n-- Schema {} of docs/api/romevi-api.json; protocol {}.\n\n",
        api.schema_version, api.protocol
    );
    for class in api
        .classes
        .iter()
        .filter(|c| c.sides.iter().any(|s| s == side))
    {
        self::class(&mut out, class);
    }
    for entry in api
        .functions
        .iter()
        .filter(|f| f.sides.iter().any(|s| s == side))
    {
        function(&mut out, entry);
    }
    tidy(out)
}

/// A native's type as LuaLS writes it.
fn lua_type(written: &str) -> &'static str {
    match written {
        "BOOL" => "boolean",
        "int" => "integer",
        "float" => "number",
        "Hash" | "Hash32" => "integer|string",
        "Hash64" => "integer",
        "Vector3" => "vector3",
        "const char*" => "string",
        "Entity" | "Ped" | "Vehicle" | "Object" | "Pickup" => "romevi.Entity",
        "Any" => "any",
        other if other.ends_with('*') => "any",
        _ => "integer",
    }
}

fn native(out: &mut String, native: &Native) {
    let _ = writeln!(
        out,
        "---{} `{}` ({}). Name known: {}. [Reference]({})",
        native.name, native.hash, native.namespace, native.confidence, native.docs_page
    );
    if native.refused.as_deref() == Some("crash") {
        out.push_str("---@deprecated Refused: it crashes the game.\n");
    }
    for example in &native.examples {
        let _ = writeln!(out, "---\n---**{}**\n---```lua", one_line(&example.title));
        comment(out, &example.lua);
        out.push_str("---```\n");
    }
    let mut names: Vec<String> = Vec::new();
    for param in &native.params {
        let mut name = identifier(&param.name);
        while names.contains(&name) {
            name.push('_');
        }
        // A model key may be given as the model's name (`Parameter::takes_model`).
        let kind = if param.kind == "Hash64" && param.name == "modelKey" {
            "integer|string"
        } else {
            lua_type(&param.kind)
        };
        let _ = writeln!(out, "---@param {name} {kind} {}", param.kind);
        names.push(name);
    }
    if native.returns != "void" {
        let returns = native.returns.split('/').next().unwrap_or_default();
        let _ = writeln!(out, "---@return {} # {}", lua_type(returns), native.returns);
    }
    let _ = writeln!(out, "function {}({}) end", native.name, names.join(", "));
    for alias in native.pascal_name.iter().chain(&native.aliases) {
        if alias != &native.name {
            let _ = writeln!(out, "{alias} = {}", native.name);
        }
    }
    out.push('\n');
}

/// Every native that runs, as the globals in-game functions and legacy client scripts call
/// (both spellings), and the names server scripts give `InvokeNative`.
pub fn natives(api: &Api) -> String {
    let mut out = format!(
        "---@meta romevi-natives\n-- The natives of game build {}: globals in in-game functions and legacy client scripts, by either spelling; server scripts name them to InvokeNative.\n-- Generated by `cargo run -p romevi-api` from crates/romevi-session/data/natives.tsv: do not edit.\n\n---A handle to an entity in one player's game: 32 hex digits. It means nothing in another game.\n---@alias romevi.Entity string\n\n---What InvokeNative and AwaitNative take: a native's name in either spelling, or its hash as a string.\n---@alias romevi.NativeName string\n",
        api.game_build
    );
    for entry in api.natives.entries.iter().filter(|n| n.refused.is_none()) {
        let _ = writeln!(out, "---| \"{}\"", entry.name);
    }
    out.push('\n');
    for entry in api
        .natives
        .entries
        .iter()
        .filter(|n| n.refused.as_deref() != Some("unnamed"))
    {
        native(&mut out, entry);
    }
    tidy(out)
}
