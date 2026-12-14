//! LuaLS definition files (`---@meta`) for the editor extension: one for each place scripts run,
//! and one for the natives.
use crate::{
    docs::{Example, Param, Return},
    model::{Api, Class, Function, Native, OldClass},
};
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

fn old_class(out: &mut String, class: &OldClass) {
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

/// The words of an entry, as `---` lines: its summary, description, examples and `see`.
fn words(out: &mut String, summary: &str, description: &str, examples: &[Example], see: &[String]) {
    comment(out, summary);
    if !description.is_empty() {
        out.push_str("---\n");
        comment(out, description);
    }
    for example in examples {
        let _ = writeln!(out, "---\n---**{}**\n---```lua", one_line(&example.title));
        comment(out, &example.lua);
        out.push_str("---```\n");
    }
    if !see.is_empty() {
        let _ = writeln!(out, "---\n---See: {}", see.join(", "));
    }
}

/// A line, without the space an empty doc leaves at its end.
fn push_line(out: &mut String, line: String) {
    out.push_str(line.trim_end());
    out.push('\n');
}

/// `---@param` and `---@return` lines; the parameters' names, for the definition.
fn typed(out: &mut String, params: &[Param], returns: &[Return]) -> Vec<String> {
    let mut names = Vec::new();
    for param in params {
        if param.variadic {
            push_line(
                out,
                format!("---@param ... {} {}", param.kind, one_line(&param.doc)),
            );
            names.push("...".to_owned());
        } else {
            let name = identifier(&param.name);
            push_line(
                out,
                format!(
                    "---@param {name}{} {} {}",
                    if param.optional { "?" } else { "" },
                    param.kind,
                    one_line(&param.doc)
                ),
            );
            names.push(name);
        }
    }
    for value in returns {
        push_line(
            out,
            format!(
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
            ),
        );
    }
    names
}

/// A `fun(...)` type of these parameters and results.
fn fun_type(params: &[Param], returns: &[String]) -> String {
    let params: Vec<String> = params
        .iter()
        .map(|p| {
            if p.variadic {
                format!("...: {}", p.kind)
            } else {
                format!(
                    "{}{}: {}",
                    identifier(&p.name),
                    if p.optional { "?" } else { "" },
                    p.kind
                )
            }
        })
        .collect();
    let mut text = format!("fun({})", params.join(", "));
    if !returns.is_empty() {
        text.push_str(": ");
        text.push_str(&returns.join(", "));
    }
    text
}

/// A class, a group or a value type of the API. A class or a value type is two LuaLS classes:
/// its objects' (`Player`: properties and methods, on a local table `Player_methods`) and its
/// global's (`romevi.class.Player`: functions, hooks and the call). A group is only its
/// global, under its own name. Members of another side are left out.
pub(crate) fn new_class(out: &mut String, class: &Class, side: &str) {
    let here = |sides: &[String]| sides.iter().any(|s| s == side);
    let group = class.kind == "group";
    if !group {
        words(
            out,
            &class.summary,
            &class.description,
            &class.examples,
            &class.see,
        );
        let parent = class
            .extends
            .as_ref()
            .map(|p| format!(" : {p}"))
            .unwrap_or_default();
        let _ = writeln!(out, "---@class {}{parent}", class.name);
        for property in class.properties.iter().filter(|p| here(&p.sides)) {
            let _ = writeln!(
                out,
                "---@field {} {} {}",
                property.name,
                property.kind,
                one_line(&property.summary)
            );
        }
        for operator in &class.operators {
            match &operator.with {
                Some(with) => {
                    let _ = writeln!(
                        out,
                        "---@operator {}({with}): {}",
                        operator.op, operator.returns
                    );
                }
                None => {
                    let _ = writeln!(out, "---@operator {}: {}", operator.op, operator.returns);
                }
            }
        }
        let _ = writeln!(out, "local {}_methods = {{}}\n", class.name);
        for method in class.methods.iter().filter(|m| here(&m.sides)) {
            words(
                out,
                &method.summary,
                &method.description,
                &method.examples,
                &method.see,
            );
            let names = typed(out, &method.params, &method.returns);
            let _ = writeln!(
                out,
                "function {}_methods:{}({}) end\n",
                class.name,
                method.name,
                names.join(", ")
            );
        }
    }
    if !class.global {
        return;
    }
    if group {
        words(
            out,
            &class.summary,
            &class.description,
            &class.examples,
            &class.see,
        );
        let _ = writeln!(out, "---@class {}", class.name);
        for property in class.properties.iter().filter(|p| here(&p.sides)) {
            let _ = writeln!(
                out,
                "---@field {} {} {}",
                property.name,
                property.kind,
                one_line(&property.summary)
            );
        }
    } else {
        comment(out, &class.summary);
        let _ = writeln!(out, "---@class romevi.class.{}", class.name);
    }
    if let Some(call) = class.call.as_ref().filter(|c| here(&c.sides)) {
        let returns: Vec<String> = call.returns.iter().map(|r| r.kind.clone()).collect();
        let _ = writeln!(out, "---@overload {}", fun_type(&call.params, &returns));
    }
    let _ = writeln!(out, "{} = {{}}\n", class.name);
    for function in class.functions.iter().filter(|f| here(&f.sides)) {
        words(
            out,
            &function.summary,
            &function.description,
            &function.examples,
            &function.see,
        );
        let names = typed(out, &function.params, &function.returns);
        let _ = writeln!(
            out,
            "function {}.{}({}) end\n",
            class.name,
            function.name,
            names.join(", ")
        );
    }
    for hook in class.hooks.iter().filter(|h| here(&h.sides)) {
        words(
            out,
            &hook.summary,
            &hook.description,
            &hook.examples,
            &hook.see,
        );
        let answer = if hook.asks {
            vec!["boolean?".to_owned()]
        } else {
            Vec::new()
        };
        let handler = Param {
            name: "fn".into(),
            kind: fun_type(&hook.args, &answer),
            doc: if hook.asks {
                "The handler: return false to refuse.".into()
            } else {
                "The handler.".into()
            },
            ..Param::default()
        };
        let mut params = hook.params.clone();
        params.push(handler);
        let names = typed(
            out,
            &params,
            &[Return {
                kind: "Handler".into(),
                name: None,
                doc: "Remove it with `handler:Remove()`.".into(),
            }],
        );
        let _ = writeln!(
            out,
            "function {}.{}({}) end\n",
            class.name,
            hook.name,
            names.join(", ")
        );
    }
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
    let on_side = |sides: &[String]| sides.iter().any(|s| s == side);
    if side != "legacy" {
        if !api.reasons.is_empty() {
            out.push_str(
                "---What a method gives with `false` when the world says no.\n---@alias reason\n",
            );
            for reason in &api.reasons {
                let _ = writeln!(
                    out,
                    "---| '{}' # {}",
                    reason.name,
                    one_line(&reason.summary)
                );
            }
            out.push('\n');
        }
        for shape in &api.shapes {
            comment(&mut out, &shape.summary);
            if !shape.description.is_empty() {
                out.push_str("---\n");
                comment(&mut out, &shape.description);
            }
            let _ = writeln!(out, "---@class {}", shape.name);
            for field in &shape.fields {
                let _ = writeln!(
                    out,
                    "---@field {}{} {} {}",
                    field.name,
                    if field.optional { "?" } else { "" },
                    field.kind,
                    one_line(&field.doc)
                );
            }
            out.push('\n');
        }
        for class in api.classes.iter().filter(|c| on_side(&c.sides)) {
            new_class(&mut out, class, side);
        }
    }
    for class in api
        .old_classes
        .iter()
        .filter(|c| c.sides.iter().any(|s| s == side))
    {
        old_class(&mut out, class);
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
    domains(&mut out, api);
    tidy(out)
}

/// A parameter's type as the scripting API takes it (4.4).
fn new_param_type(param: &crate::model::NativeParam) -> &'static str {
    match param.kind.as_str() {
        "Hash64" if param.name == "modelKey" => "integer|string",
        "Vector3" => "Vector3",
        "Entity" | "Ped" | "Vehicle" | "Object" | "Pickup" => "romevi.native.Entity",
        "Any" => "number|boolean|romevi.native.Handle",
        other if other.ends_with('*') => "romevi.native.Out",
        other => lua_type(other),
    }
}

/// A result's type as the scripting API gives it.
fn new_result_type(written: &str) -> &'static str {
    match written {
        "Vector3" => "Vector3",
        "Entity" | "Ped" | "Vehicle" | "Object" | "Pickup" => "romevi.native.Handle?",
        "Hash" | "Hash32" => "integer",
        "Any" => "number",
        other => lua_type(other),
    }
}

/// The scripting API's natives (4.7): one class per domain, every native a typed function
/// (`Native.Ped.NAME` in an in-game function, `player.Native.Await.Ped.NAME` on the server),
/// and a compact second set without results for `player.Native.Ped.NAME`.
fn domains(out: &mut String, api: &Api) {
    out.push_str(
        "-- The scripting API: Native.<Domain>.<NAME>(...) in an in-game function, \
         player.Native.<Domain>.<NAME>(...) and player.Native.Await.<Domain>.<NAME>(...) on the server.\n\n\
         ---The game's own value for an entity, which its natives return: it means something only in the \
         game it came from, while the entity lives.\n---@class romevi.native.Handle\n\n\
         ---What a native takes for an entity: a handle of that game, or an API object (a player is their ped).\n\
         ---@alias romevi.native.Entity romevi.native.Handle|Player|Ped|Vehicle|Object|Pickup\n\n\
         ---Room for a native to write into: `Native.Out(kind)`. What it wrote comes back after the native's result.\n\
         ---@class romevi.native.Out\n\n",
    );
    let callable: Vec<&Native> = api
        .natives
        .entries
        .iter()
        .filter(|n| n.refused.is_none())
        .collect();
    let mut names: Vec<&str> = callable.iter().map(|n| n.domain.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    for domain in &names {
        let _ = writeln!(
            out,
            "---The game's natives of its {} namespace.\n---@class romevi.native.domain.{domain}\nlocal Native_{domain} = {{}}\n",
            domain.to_ascii_uppercase()
        );
        for native in callable.iter().filter(|n| n.domain == *domain) {
            let _ = writeln!(
                out,
                "---`{}`. Name known: {}.",
                native.hash, native.confidence
            );
            let params = native_params(native);
            for (name, kind, written) in &params {
                let _ = writeln!(out, "---@param {name} {kind} {written}");
            }
            if native.returns != "void" {
                let returns = native.returns.split('/').next().unwrap_or_default();
                let _ = writeln!(
                    out,
                    "---@return {} # {}",
                    new_result_type(returns),
                    native.returns
                );
            }
            let list: Vec<&str> = params.iter().map(|(name, _, _)| name.as_str()).collect();
            let _ = writeln!(
                out,
                "function Native_{domain}.{}({}) end\n",
                native.name,
                list.join(", ")
            );
        }
        let _ = writeln!(
            out,
            "---{} natives sent to a player's game: nothing comes back.\n---@class romevi.native.send.{domain}",
            domain.to_ascii_uppercase()
        );
        for native in callable.iter().filter(|n| n.domain == *domain) {
            let params: Vec<String> = native_params(native)
                .into_iter()
                .map(|(name, kind, _)| format!("{name}: {kind}"))
                .collect();
            let _ = writeln!(out, "---@field {} fun({})", native.name, params.join(", "));
        }
        out.push('\n');
    }
    out.push_str(
        "---Every native, by domain: in an in-game function they run in that game, now.\n---@class Native\n",
    );
    for domain in &names {
        let _ = writeln!(out, "---@field {domain} romevi.native.domain.{domain}");
    }
    out.push_str(
        "\n---Natives run in this player's game: sent, and nothing comes back. `.Await` waits for the result.\n\
         ---@class romevi.native.Player\n---@field Await romevi.native.Await\n",
    );
    for domain in &names {
        let _ = writeln!(out, "---@field {domain} romevi.native.send.{domain}");
    }
    out.push_str(
        "\n---Natives run in this player's game, waiting in the thread for each result.\n---@class romevi.native.Await\n",
    );
    for domain in &names {
        let _ = writeln!(out, "---@field {domain} romevi.native.domain.{domain}");
    }
}

/// A native's parameters for the scripting API: name, type, the table's type.
fn native_params(native: &Native) -> Vec<(String, &'static str, String)> {
    let mut list: Vec<(String, &'static str, String)> = Vec::new();
    for param in &native.params {
        let mut name = identifier(&param.name);
        while list.iter().any(|(other, _, _)| *other == name) {
            name.push('_');
        }
        list.push((name, new_param_type(param), param.kind.clone()));
    }
    list
}
