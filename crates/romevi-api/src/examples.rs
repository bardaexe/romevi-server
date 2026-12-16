// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Rule 4 of the reference (docs/design/SCRIPT-API.md, 8.5): the examples. Each example is a
//! server script, as the brief of section 10 says, and is checked here:
//!
//! - it is Lua 5.4 that parses;
//! - every name it uses exists on the side where it is used: on the server, or inside an
//!   in-game function (`InGameFunction(function(...) ... end)`, where only the names of 5.2
//!   are), and every native is called by its name in its domain, with as many arguments as it
//!   has parameters (a `Vector3` may be three numbers);
//! - the brief's hard rules (10.1) that a machine can check: no `...` placeholder, no weapon,
//!   model, weather, key, animation or web address but those rule 5 allows (or the entry's own
//!   reference gives), no position farther than 30 m from the one it allows, 3 to 12 lines (16
//!   with an in-game function, as the brief's own model has 13), none of the deleted API's names,
//!   no other platform named;
//! - it sits in its entry's examples file: beside the `*.api.toml` that describes the entry, or
//!   for a native in the file of its domain;
//! - it starts as a resource of its own in the server's resource host, its manifest
//!   `script 'server.lua'`, runs its first tick and stops, without an error;
//! - with [`COVERAGE`] on, every class, function, method and hook has an example, and no native's
//!   example is still `todo`.
use crate::{
    build::Reference,
    docs::{Example, NATIVE_EXAMPLES, Param},
    model::{Api, Native},
};
use std::collections::{BTreeMap, BTreeSet};

/// Whether every class, function, method and hook must have an example, and no native's
/// example may be left `todo`. On since the examples were written (phase 7).
pub const COVERAGE: bool = true;

/// Ids that may go without an example for now, each because it cannot be shown honestly yet:
/// rule 12 of 10.1 says to leave such an entry out rather than guess.
const WITHOUT_EXAMPLE: [&str; 1] = [
    // No control name or hash is documented yet, and rule 5 allows none.
    "ref:method/Player:DisableControls",
];

/// What the check found.
#[derive(Default)]
pub struct Report {
    /// Examples that break a rule, each with its file, id and title.
    pub problems: Vec<String>,
    /// Ids that must have an example and have none: `(the file it goes in, the id)`.
    pub missing: Vec<(String, String)>,
    /// Natives' examples still to be written: `(file, id)`.
    pub todo: Vec<(String, String)>,
    /// Examples checked.
    pub checked: usize,
}

impl Report {
    /// The problems as one error, if any; with [`COVERAGE`] on, missing and todo ids too.
    pub fn result(&self) -> anyhow::Result<()> {
        let mut lines = self.problems.clone();
        if COVERAGE {
            lines.extend(
                self.missing
                    .iter()
                    .map(|(file, id)| format!("{file}: `{id}` has no example")),
            );
            lines.extend(
                self.todo
                    .iter()
                    .map(|(file, id)| format!("{file}: the example of `{id}` is still todo")),
            );
        }
        if lines.is_empty() {
            return Ok(());
        }
        anyhow::bail!(
            "the examples break the brief (docs/design/SCRIPT-API.md, section 10) ({} problems):\n- {}",
            lines.len(),
            lines.join("\n- ")
        )
    }

    /// One line for the end of a run.
    pub fn summary(&self) -> String {
        let coverage = if COVERAGE {
            "coverage is on".to_owned()
        } else {
            format!(
                "coverage is off (COVERAGE in crates/romevi-api/src/examples.rs): {} ids have no \
                 example and {} natives' examples are todo; `cargo run -p romevi-api -- --missing` \
                 lists them",
                self.missing.len(),
                self.todo.len()
            )
        };
        format!("{} examples follow the brief; {coverage}", self.checked)
    }
}

/// The models, weapons, weathers, keys and animations rule 5 of the brief allows.
const MODELS: [&str; 6] = [
    "airbus",
    "s_m_x_aa_securityguard_00",
    "s_m_x_mc_tacticalheavy_00",
    "prop_am_barrier_rope_01c",
    "prop_am_gate_compound_02b_l",
    "prop_am_com_bag_firstaid_01a",
];
const WEAPONS: [&str; 1] = ["WEAPONSPEC_PISTOL_SERVICE_DEFAULT"];
const WEATHERS: [&str; 1] = ["CLEAR"];
const KEYS: [&str; 2] = ["E", "F5"];
const DICTIONARIES: [&str; 1] = ["your@dictionary"];
const CLIPS: [&str; 1] = ["your_clip"];
/// The position rule 5 allows, and how far from it a point may be.
const PLACE: [f64; 3] = [-990.0, -2700.0, 20.0];
const NEAR: f64 = 30.0;

/// The game's weather names: any but `CLEAR` is one rule 5 does not allow.
const WEATHER_NAMES: [&str; 27] = [
    "CLEAR",
    "EXTRASUNNY",
    "SUNNY",
    "CLOUDS",
    "CLOUDY",
    "OVERCAST",
    "OVERCASTDARK",
    "RAIN",
    "DRIZZLE",
    "SHOWER",
    "CLEARING",
    "THUNDER",
    "THUNDERSTORM",
    "HURRICANE",
    "SMOG",
    "FOG",
    "FOGGY",
    "MISTY",
    "XMAS",
    "SNOW",
    "SNOWLIGHT",
    "SNOWCLEARING",
    "BLIZZARD",
    "GROUNDBLIZZARD",
    "WHITEOUT",
    "SANDSTORM",
    "HALLOWEEN",
];

/// The deleted API's names (section 2.1, "Today"), which no example may use as a name.
const OLD_NAMES: &[&str] = &[
    "source",
    "Citizen",
    "AddEventHandler",
    "CancelEvent",
    "CreateThread",
    "GetConvar",
    "GetConvarInt",
    "GetCurrentResourceName",
    "GetGameTimer",
    "LoadResourceFile",
    "RegisterNetEvent",
    "SetTimeout",
    "TriggerClientEvent",
    "TriggerEvent",
    "TriggerServerEvent",
    "Wait",
    "WasEventCanceled",
    "exports",
    "json",
    "norm",
    "promise",
    "quat",
    "vec",
    "vec2",
    "vec3",
    "vec4",
    "vector2",
    "vector3",
    "vector4",
    "AwaitNative",
    "InvokeNative",
    "NativeOut",
    "GetHashKey",
    "GetModelKey",
    "MySQL",
    "RegisterCommand",
    "ExecuteCommand",
    "GetPlayerName",
    "GetPlayers",
    "GetPlayerPed",
    "GetPlayerIdentifier",
    "GetPlayerIdentifiers",
    "GetNumPlayerIdentifiers",
    "GetPlayerHealth",
    "GetEntityCoords",
    "SetEntityCoords",
    "SpawnPlayer",
    "DespawnPlayer",
    "DropPlayer",
    "IsPlayerAdmin",
    "IsPlayerDead",
    "IsAceAllowed",
    "IsPlayerAceAllowed",
    "IsPrincipalAceAllowed",
    "SetPlayerTeam",
    "AddSafeZone",
    "RemoveSafeZone",
    "SetFriendlyFire",
    "SetWeaponDamage",
    "AddExplosion",
    "AddNoBlastZone",
    "RemoveNoBlastZone",
    "SetExplosionAllowed",
    "SetExplosionDamage",
    "SetFireAllowed",
    "SetPlayerOnFire",
    "SetProjectileAllowed",
    "StartFire",
    "AddDoorToSystem",
    "CreateObject",
    "CreateObjectNoOffset",
    "CreatePickup",
    "DoorSystemGetDoorState",
    "DoorSystemSetDoorState",
    "FreezeEntityPosition",
    "GetAllObjects",
    "IsDoorRegisteredWithSystem",
    "IsEntityPositionFrozen",
    "IsPickupAvailable",
    "RemoveDoorFromSystem",
    "AddRelationshipGroup",
    "ClearPedSecondaryTask",
    "ClearPedTasks",
    "ClearPedTasksImmediately",
    "ClearRelationshipBetweenGroups",
    "CreatePed",
    "CreatePedInsideVehicle",
    "GetAllPeds",
    "GetEntityHealth",
    "GetEntityInvincible",
    "GetEntityMaxHealth",
    "GetPedArmour",
    "GetPedRelationshipGroupHash",
    "GetPedTask",
    "GetRelationshipBetweenGroups",
    "GetSelectedPedWeapon",
    "GiveWeaponToPed",
    "IsEntityDead",
    "IsPedDeadOrDying",
    "RemoveAllPedWeapons",
    "RemoveWeaponFromPed",
    "SetEntityHealth",
    "SetEntityInvincible",
    "SetPedArmour",
    "SetPedMaxHealth",
    "SetPedRelationshipGroupHash",
    "SetPlayerHealth",
    "SetRelationshipBetweenGroups",
    "TaskCombatPed",
    "TaskEnterVehicle",
    "TaskFollowNavMeshToCoord",
    "TaskFollowToOffsetOfEntity",
    "TaskGoStraightToCoord",
    "TaskGoToCoordAnyMeans",
    "TaskGoToEntity",
    "TaskPlayAnim",
    "TaskStandStill",
    "TaskWanderStandard",
    "ClearDiscordRichPresence",
    "SetDiscordAppId",
    "SetDiscordRichPresenceAction",
    "SetDiscordRichPresenceAsset",
    "SetDiscordRichPresenceAssetSmall",
    "SetDiscordRichPresenceAssetSmallText",
    "SetDiscordRichPresenceAssetText",
    "SetDiscordRichPresenceDetails",
    "SetRichPresence",
    "CreateVehicle",
    "DeleteEntity",
    "DoesEntityExist",
    "GetAllVehicles",
    "GetEntityCreator",
    "GetEntityHeading",
    "GetEntityModel",
    "GetEntityPopulationType",
    "GetEntitySpeed",
    "GetEntityType",
    "GetEntityVelocity",
    "GetIsVehicleEngineRunning",
    "GetPedInVehicleSeat",
    "GetPedVehicleSeat",
    "GetVehicleBodyHealth",
    "GetVehicleDoorLockStatus",
    "GetVehicleEngineHealth",
    "GetVehiclePedIsIn",
    "IsVehicleDestroyed",
    "NetworkGetEntityOwner",
    "SetEntityHeading",
    "SetEntityOrphanMode",
    "SetEntityVelocity",
    "SetPedIntoVehicle",
    "SetStreetModelAllowed",
    "SetVehicleBodyHealth",
    "SetVehicleDoorsLocked",
    "SetVehicleEngineHealth",
    "SetVehicleEngineOn",
    "TaskLeaveVehicle",
    "WreckVehicle",
    "DeleteRoutingBucket",
    "FreezeRoutingBucketTime",
    "GetEntityRoutingBucket",
    "GetPlayerRoutingBucket",
    "GetPlayersInRoutingBucket",
    "GetRoutingBucketTime",
    "GetRoutingBucketWeather",
    "GetRoutingBuckets",
    "SetEntityRoutingBucket",
    "SetPlayerRoutingBucket",
    "SetRoutingBucketEntityLockdownMode",
    "SetRoutingBucketPopulationEnabled",
    "SetRoutingBucketTime",
    "SetRoutingBucketWeather",
    "DisableControls",
    "Preload",
    "RegisterKeyMapping",
    "GetGameMode",
    "GetResourceKvp",
    "SetResourceKvp",
    "GetPlayerProfile",
    "PerformHttpRequest",
    "PerformHttpRequestAwait",
    "RegisterNUICallback",
    "RegisterNuiCallback",
    "SendNUIMessage",
    "SetNuiFocus",
    "IsKeyDown",
    "IsKeyJustPressed",
    "IsKeyJustReleased",
    "OnMessage",
    "Report",
    "PLAYER_PED_ID",
];

/// Words that name another platform, matched in lower case on word boundaries: the words test
/// of `romevi-script` (`tests/words.rs`) has the same platforms, and these besides, for an
/// example only (GTA V, which the docs may name). Spelt in pieces so that this file passes that
/// test.
const PLATFORMS: [&str; 23] = [
    concat!("fiv", "e m"),
    concat!("fi", "vem"),
    concat!("c", "fx"),
    concat!("citi", "zenfx"),
    concat!("re", "dm"),
    concat!("al", "t:v"),
    concat!("al", "tv"),
    concat!("al", "t-v"),
    concat!("rag", "emp"),
    concat!("rag", "e mp"),
    concat!("rag", "e:mp"),
    concat!("sa", "-mp"),
    concat!("ope", "n.mp"),
    concat!("multi th", "eft auto"),
    concat!("txa", "dmin"),
    concat!("fxman", "ifest"),
    concat!("gt", "a v"),
    concat!("gt", "av"),
    concat!("gt", "a 5"),
    concat!("gt", "a5"),
    concat!("grand the", "ft auto v"),
    concat!("scrip", "thook"),
    concat!("no", "va"),
];

/// What a page's JavaScript may not use: only the page's `Nui` object talks to the server.
const OLD_PAGE: [&str; 3] = [
    "GetParentResourceName",
    "fetch(",
    "addEventListener('message'",
];

/// Lua's string methods, which `text:upper()` reaches.
const STRING_METHODS: [&str; 17] = [
    "byte", "char", "dump", "find", "format", "gmatch", "gsub", "len", "lower", "match", "rep",
    "reverse", "sub", "upper", "pack", "packsize", "unpack",
];

const KEYWORDS: [&str; 22] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

// ---------------------------------------------------------------------------------------------
// What the reference says, by side.

#[derive(Default)]
struct ClassView {
    extends: Option<String>,
    /// Functions and hooks, with what they take (a hook: what comes before its handler).
    functions: BTreeMap<String, Vec<Param>>,
    properties: BTreeSet<String>,
}

#[derive(Default)]
struct Side {
    name: &'static str,
    /// Every global name a script of this side has.
    globals: BTreeSet<String>,
    /// For a global table of Lua's library, its fields (`string.format`).
    library: BTreeMap<String, BTreeSet<String>>,
    /// The classes and groups scripts find by name.
    classes: BTreeMap<String, ClassView>,
    /// Every method, with what it takes, in each class that has it.
    methods: BTreeMap<String, Vec<Vec<Param>>>,
    /// Every member's name: properties, functions, hooks and methods.
    members: BTreeSet<String>,
}

impl Side {
    fn where_(&self) -> &'static str {
        if self.name == "server" {
            "on the server"
        } else {
            "inside an in-game function"
        }
    }

    /// A function, hook or property of a class (or the class it builds on).
    fn member(&self, class: &str, name: &str) -> Option<Option<&Vec<Param>>> {
        let mut at = Some(class);
        while let Some(class) = at {
            let view = self.classes.get(class)?;
            if let Some(params) = view.functions.get(name) {
                return Some(Some(params));
            }
            if view.properties.contains(name) {
                return Some(None);
            }
            at = view.extends.as_deref();
        }
        None
    }
}

struct Natives<'a> {
    /// Callable natives by domain, then name.
    domains: BTreeMap<&'a str, BTreeMap<&'a str, &'a Native>>,
    /// Every native by name, refused ones too.
    all: BTreeMap<&'a str, &'a Native>,
    /// Older names, and the native's own.
    aliases: BTreeMap<&'a str, &'a Native>,
}

struct Index<'a> {
    server: Side,
    ingame: Side,
    natives: Natives<'a>,
}

impl<'a> Index<'a> {
    fn new(reference: &'a Reference) -> Self {
        let api = &reference.api;
        let side = |name: &'static str| {
            let (surface, baseline) = reference.facts.side(name);
            let mut side = Side {
                name,
                ..Side::default()
            };
            for global in surface.iter().chain(baseline) {
                let mut parts = global.name.split(['.', ':']);
                let root = parts.next().unwrap_or_default().to_owned();
                if let Some(field) = parts.next() {
                    side.library
                        .entry(root.clone())
                        .or_default()
                        .insert(field.to_owned());
                }
                side.globals.insert(root);
            }
            for global in api.globals.iter().filter(|g| on(&g.sides, name)) {
                side.globals.insert(global.name.clone());
            }
            for class in api.classes.iter().filter(|c| on(&c.sides, name)) {
                let mut view = ClassView {
                    extends: class.extends.clone(),
                    ..ClassView::default()
                };
                for function in class.functions.iter().filter(|f| on(&f.sides, name)) {
                    view.functions
                        .insert(function.name.clone(), function.params.clone());
                    side.members.insert(function.name.clone());
                }
                for hook in class.hooks.iter().filter(|h| on(&h.sides, name)) {
                    view.functions
                        .insert(hook.name.clone(), hook.params.clone());
                    side.members.insert(hook.name.clone());
                }
                for property in class.properties.iter().filter(|p| on(&p.sides, name)) {
                    view.properties.insert(property.name.clone());
                    side.members.insert(property.name.clone());
                }
                for method in class.methods.iter().filter(|m| on(&m.sides, name)) {
                    side.methods
                        .entry(method.name.clone())
                        .or_default()
                        .push(method.params.clone());
                    side.members.insert(method.name.clone());
                }
                if class.global {
                    side.globals.insert(class.name.clone());
                    side.classes.insert(class.name.clone(), view);
                }
            }
            side
        };
        let mut natives = Natives {
            domains: BTreeMap::new(),
            all: BTreeMap::new(),
            aliases: BTreeMap::new(),
        };
        for native in &api.natives.entries {
            natives.all.insert(&native.name, native);
            for alias in &native.aliases {
                natives.aliases.insert(alias, native);
            }
            if native.refused.is_none() {
                natives
                    .domains
                    .entry(&native.domain)
                    .or_default()
                    .insert(&native.name, native);
            }
        }
        Self {
            server: side("server"),
            ingame: side("ingame"),
            natives,
        }
    }
}

fn on(sides: &[String], side: &str) -> bool {
    sides.iter().any(|s| s == side)
}

// ---------------------------------------------------------------------------------------------
// Entries: where each id's example goes, and what its reference says.

struct Entry {
    /// The examples file it goes in; none for a native (the file of its domain).
    home: Option<String>,
    /// Whether rule 4 wants an example of it: a class, function, method or hook.
    required: bool,
    /// Its reference's words, for the names it gives itself.
    text: String,
    /// A native's domain.
    domain: Option<String>,
}

/// `crates/x/y.api.toml` -> `crates/x/y.examples.toml`.
pub fn home_of(defined_in: &str) -> String {
    match defined_in.strip_suffix(".api.toml") {
        Some(stem) => format!("{stem}.examples.toml"),
        None => defined_in.to_owned(),
    }
}

fn params_text(params: &[Param]) -> String {
    params
        .iter()
        .map(|p| format!("{} {}", p.kind, p.doc))
        .collect::<Vec<_>>()
        .join(" ")
}

fn entries(api: &Api) -> BTreeMap<String, Entry> {
    let mut entries = BTreeMap::new();
    let mut add = |id: &str, defined_in: &str, required: bool, text: String| {
        entries.insert(
            id.to_owned(),
            Entry {
                home: Some(home_of(defined_in)),
                required,
                text,
                domain: None,
            },
        );
    };
    for class in &api.classes {
        let mut text = format!("{} {}", class.summary, class.description);
        if let Some(call) = &class.call {
            text.push(' ');
            text.push_str(&params_text(&call.params));
        }
        add(&class.id, &class.defined_in, true, text);
        for member in class.functions.iter().chain(&class.methods) {
            let returns: Vec<String> = member
                .returns
                .iter()
                .map(|r| format!("{} {}", r.kind, r.doc))
                .collect();
            add(
                &member.id,
                &member.defined_in,
                true,
                format!(
                    "{} {} {} {}",
                    member.summary,
                    member.description,
                    params_text(&member.params),
                    returns.join(" ")
                ),
            );
        }
        for property in &class.properties {
            add(
                &property.id,
                &property.defined_in,
                false,
                format!(
                    "{} {} {}",
                    property.kind, property.summary, property.description
                ),
            );
        }
        for hook in &class.hooks {
            add(
                &hook.id,
                &hook.defined_in,
                true,
                format!(
                    "{} {} {} {}",
                    hook.summary,
                    hook.description,
                    params_text(&hook.params),
                    params_text(&hook.args)
                ),
            );
        }
    }
    for global in &api.globals {
        add(
            &global.id,
            &global.defined_in,
            false,
            format!(
                "{} {} {}",
                global.summary,
                global.description,
                params_text(&global.params)
            ),
        );
    }
    for member in &api.page {
        add(
            &member.id,
            &member.defined_in,
            false,
            format!(
                "{} {} {}",
                member.summary,
                member.description,
                params_text(&member.params)
            ),
        );
    }
    for native in &api.natives.entries {
        entries.insert(
            native.id.clone(),
            Entry {
                home: None,
                required: false,
                text: String::new(),
                domain: Some(native.domain.clone()),
            },
        );
    }
    entries
}

/// The names a reference's words give: `'quoted'` and `` `code` `` (without its quotes).
fn given_names(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for (index, piece) in text.split('`').enumerate() {
        if index % 2 == 1 {
            names.insert(piece.trim_matches(['\'', '"']).to_owned());
        }
    }
    let mut rest = text;
    while let Some(start) = rest.find('\'') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('\'') else { break };
        let word = &after[..end];
        if !word.is_empty() && !word.contains(char::is_whitespace) {
            names.insert(word.to_owned());
        }
        rest = &after[end + 1..];
    }
    names
}

// ---------------------------------------------------------------------------------------------
// Lua, as tokens.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tk {
    Name,
    Str,
    Num,
    Sym,
}

#[derive(Clone, Debug)]
struct Token {
    kind: Tk,
    text: String,
    line: usize,
}

impl Token {
    fn is(&self, kind: Tk, text: &str) -> bool {
        self.kind == kind && self.text == text
    }
    fn sym(&self, text: &str) -> bool {
        self.is(Tk::Sym, text)
    }
    fn word(&self, text: &str) -> bool {
        self.is(Tk::Name, text)
    }
}

/// `[`, any number of `=`, `[` at `at`: the level and where the text starts.
fn long_open(c: &[char], at: usize) -> Option<(usize, usize)> {
    if c.get(at) != Some(&'[') {
        return None;
    }
    let mut level = 0;
    while c.get(at + 1 + level) == Some(&'=') {
        level += 1;
    }
    (c.get(at + 1 + level) == Some(&'[')).then_some((level, at + 2 + level))
}

/// A long string's or comment's text from `from` to its `]==]`: the text, where it ends, its
/// line breaks.
fn long_body(c: &[char], from: usize, level: usize) -> (String, usize, usize) {
    let mut at = from;
    while at < c.len() {
        if c[at] == ']'
            && (1..=level).all(|n| c.get(at + n) == Some(&'='))
            && c.get(at + level + 1) == Some(&']')
        {
            let text: String = c[from..at].iter().collect();
            let lines = text.matches('\n').count();
            return (text, at + level + 2, lines);
        }
        at += 1;
    }
    let text: String = c[from..].iter().collect();
    let lines = text.matches('\n').count();
    (text, c.len(), lines)
}

/// The tokens of `code`, and its comments with their lines.
fn lex(code: &str) -> (Vec<Token>, Vec<(usize, String)>) {
    const LONG: [&str; 9] = ["..", "==", "~=", "<=", ">=", "//", "::", "<<", ">>"];
    let c: Vec<char> = code.chars().collect();
    let (mut tokens, mut comments) = (Vec::new(), Vec::new());
    let (mut i, mut line) = (0, 1);
    let push = |tokens: &mut Vec<Token>, kind, text: String, line| {
        tokens.push(Token { kind, text, line });
    };
    while i < c.len() {
        let ch = c[i];
        if ch == '\n' {
            line += 1;
            i += 1;
        } else if ch.is_whitespace() {
            i += 1;
        } else if ch == '-' && c.get(i + 1) == Some(&'-') {
            i += 2;
            if let Some((level, from)) = long_open(&c, i) {
                let (text, end, lines) = long_body(&c, from, level);
                comments.push((line, text));
                line += lines;
                i = end;
            } else {
                let start = i;
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                comments.push((line, c[start..i].iter().collect()));
            }
        } else if let Some((level, from)) = long_open(&c, i) {
            let (text, end, lines) = long_body(&c, from, level);
            push(&mut tokens, Tk::Str, text, line);
            line += lines;
            i = end;
        } else if ch == '\'' || ch == '"' {
            let start = line;
            let mut text = String::new();
            i += 1;
            while i < c.len() && c[i] != ch {
                if c[i] == '\\' && i + 1 < c.len() {
                    i += 1;
                }
                if c[i] == '\n' {
                    line += 1;
                }
                text.push(c[i]);
                i += 1;
            }
            i += 1;
            push(&mut tokens, Tk::Str, text, start);
        } else if ch.is_ascii_digit()
            || (ch == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            let start = i;
            let hex = ch == '0' && matches!(c.get(i + 1), Some('x' | 'X'));
            i += 1;
            while i < c.len() {
                let d = c[i];
                let exponent = if hex { ['p', 'P'] } else { ['e', 'E'] };
                let signed = (d == '+' || d == '-') && exponent.contains(&c[i - 1]);
                if !(d.is_ascii_alphanumeric() || d == '.' || d == '_' || signed) {
                    break;
                }
                i += 1;
            }
            push(&mut tokens, Tk::Num, c[start..i].iter().collect(), line);
        } else if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            push(&mut tokens, Tk::Name, c[start..i].iter().collect(), line);
        } else {
            let three: String = c[i..(i + 3).min(c.len())].iter().collect();
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            let text = if three == "..." {
                three
            } else if LONG.contains(&two.as_str()) {
                two
            } else {
                ch.to_string()
            };
            i += text.chars().count();
            push(&mut tokens, Tk::Sym, text, line);
        }
    }
    (tokens, comments)
}

/// Where the block a `function`, `if`, `do` or `repeat` at `start` opens ends.
fn block_end(tokens: &[Token], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (at, token) in tokens.iter().enumerate().skip(start) {
        if token.kind != Tk::Name {
            continue;
        }
        match token.text.as_str() {
            "function" | "if" | "do" | "repeat" => depth += 1,
            "end" | "until" => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

/// The arguments of the call whose `(` is at `open`: each one's tokens, `start..end`.
fn call_args(tokens: &[Token], open: usize) -> Option<Vec<(usize, usize)>> {
    if !tokens.get(open)?.sym("(") {
        return None;
    }
    let (mut depth, mut block) = (0usize, 0usize);
    let mut args = Vec::new();
    let mut start = open + 1;
    for (at, token) in tokens.iter().enumerate().skip(open) {
        match (token.kind, token.text.as_str()) {
            (Tk::Sym, "(" | "{" | "[") => depth += 1,
            (Tk::Sym, ")" | "}" | "]") => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    if at > start || !args.is_empty() {
                        args.push((start, at));
                    }
                    return Some(args);
                }
            }
            (Tk::Sym, ",") if depth == 1 && block == 0 => {
                args.push((start, at));
                start = at + 1;
            }
            (Tk::Name, "function" | "if" | "do" | "repeat") => block += 1,
            (Tk::Name, "end" | "until") => block = block.saturating_sub(1),
            _ => {}
        }
    }
    None
}

/// The names `local`, function parameters and `for` declare from `tokens[from..to]`.
fn declared(tokens: &[Token], keep: impl Fn(usize) -> bool) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let name_at = |at: usize| {
        tokens
            .get(at)
            .filter(|t| t.kind == Tk::Name && !KEYWORDS.contains(&t.text.as_str()))
            .map(|t| t.text.clone())
    };
    for at in 0..tokens.len() {
        if !keep(at) {
            continue;
        }
        let token = &tokens[at];
        if token.word("local") {
            if tokens.get(at + 1).is_some_and(|t| t.word("function")) {
                names.extend(name_at(at + 2));
                continue;
            }
            let mut j = at + 1;
            while let Some(name) = name_at(j) {
                names.insert(name);
                j += 1;
                if tokens.get(j).is_some_and(|t| t.sym("<")) {
                    j += 3;
                }
                if !tokens.get(j).is_some_and(|t| t.sym(",")) {
                    break;
                }
                j += 1;
            }
        } else if token.word("function") {
            let mut j = at + 1;
            while tokens.get(j).is_some_and(|t| !t.sym("(")) {
                if tokens[j].sym(":") {
                    names.insert("self".to_owned());
                }
                j += 1;
            }
            j += 1;
            while let Some(t) = tokens.get(j) {
                if t.sym(")") {
                    break;
                }
                names.extend(name_at(j));
                j += 1;
            }
        } else if token.word("for") {
            let mut j = at + 1;
            while let Some(t) = tokens.get(j) {
                if t.sym("=") || t.word("in") {
                    break;
                }
                names.extend(name_at(j));
                j += 1;
            }
        }
    }
    names
}

// ---------------------------------------------------------------------------------------------
// One example.

/// The closest of `names` to `name`, when close enough to be a slip.
fn closest<'n>(name: &str, names: impl IntoIterator<Item = &'n str>) -> Option<&'n str> {
    let distance = |a: &str, b: &str| {
        let (a, b): (Vec<char>, Vec<char>) = (
            a.to_lowercase().chars().collect(),
            b.to_lowercase().chars().collect(),
        );
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.iter().enumerate() {
            let mut previous = row[0];
            row[0] = i + 1;
            for (j, cb) in b.iter().enumerate() {
                let here = row[j + 1];
                row[j + 1] = (row[j + 1] + 1)
                    .min(row[j] + 1)
                    .min(previous + usize::from(ca != cb));
                previous = here;
            }
        }
        row[b.len()]
    };
    names
        .into_iter()
        .map(|n| (distance(name, n), n))
        .filter(|(d, _)| *d <= name.chars().count().max(4) / 3)
        .min()
        .map(|(_, n)| n)
}

fn did_you_mean(found: Option<&str>) -> String {
    found
        .map(|n| format!(" (did you mean `{n}`?)"))
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Name {
    Model,
    Weapon,
    Weather,
    Key,
    Dictionary,
    Clip,
}

impl Name {
    fn allowed(self) -> &'static [&'static str] {
        match self {
            Self::Model => &MODELS,
            Self::Weapon => &WEAPONS,
            Self::Weather => &WEATHERS,
            Self::Key => &KEYS,
            Self::Dictionary => &DICTIONARIES,
            Self::Clip => &CLIPS,
        }
    }
    fn word(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::Weapon => "weapon",
            Self::Weather => "weather",
            Self::Key => "key",
            Self::Dictionary => "animation dictionary",
            Self::Clip => "animation",
        }
    }
}

/// What kind of name a parameter or a table field takes, by its name (and type).
fn name_kind(name: &str, kind: &str, member: &str) -> Option<Name> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("weapon") {
        Some(Name::Weapon)
    } else if lower.contains("model") {
        Some(Name::Model)
    } else if lower.contains("weather") {
        Some(Name::Weather)
    } else if lower == "key" && kind.contains("integer") {
        Some(Name::Key)
    } else if lower.contains("dict")
        && (lower.contains("anim") || member.to_ascii_lowercase().contains("anim"))
    {
        Some(Name::Dictionary)
    } else if lower.contains("clip")
        || (lower.contains("anim") && lower.contains("name"))
        || (lower == "name" && member.to_ascii_lowercase().contains("anim"))
    {
        Some(Name::Clip)
    } else if member == "Hash.Model" {
        Some(Name::Model)
    } else {
        None
    }
}

struct Check<'a, 'r> {
    index: &'a Index<'r>,
    given: BTreeSet<String>,
    tokens: Vec<Token>,
    /// Whether each token is inside an in-game function.
    ingame: Vec<bool>,
    server_locals: BTreeSet<String>,
    ingame_locals: BTreeSet<String>,
    /// Tokens a native's call took.
    taken: BTreeSet<usize>,
    /// Field names the example makes itself: a table's keys, an export's name (`'Balance'`).
    own: BTreeSet<String>,
    problems: Vec<String>,
}

impl<'a, 'r> Check<'a, 'r> {
    fn side(&self, at: usize) -> &'a Side {
        if self.ingame.get(at).copied().unwrap_or(false) {
            &self.index.ingame
        } else {
            &self.index.server
        }
    }

    fn local(&self, at: usize, name: &str) -> bool {
        if self.ingame[at] {
            self.ingame_locals.contains(name)
        } else {
            self.server_locals.contains(name)
        }
    }

    fn problem(&mut self, at: usize, text: String) {
        let line = self.tokens.get(at).map_or(0, |t| t.line);
        self.problems.push(format!("line {line}: {text}"));
    }

    /// A name, not a field, that is not a local: a global of its side.
    fn free(&self, at: usize) -> bool {
        let token = &self.tokens[at];
        token.kind == Tk::Name
            && !KEYWORDS.contains(&token.text.as_str())
            && !(at > 0 && (self.tokens[at - 1].sym(".") || self.tokens[at - 1].sym(":")))
            && !self.local(at, &token.text)
    }

    fn run(&mut self) {
        let mut brackets: Vec<&str> = Vec::new();
        for at in 0..self.tokens.len() {
            let token = self.tokens[at].clone();
            match (token.kind, token.text.as_str()) {
                (Tk::Sym, "(") => brackets.push("("),
                (Tk::Sym, "{") => brackets.push("{"),
                (Tk::Sym, "[") => brackets.push("["),
                (Tk::Sym, ")" | "}" | "]") => {
                    brackets.pop();
                }
                (Tk::Sym, "...") => self.problem(
                    at,
                    "`...` stands for code that is not there; every example is whole (10.1, rule 2)"
                        .into(),
                ),
                (Tk::Str, text) => self.string(at, text, None),
                (Tk::Name, _) => self.name(at, brackets.last().copied()),
                _ => {}
            }
        }
    }

    fn name(&mut self, at: usize, bracket: Option<&str>) {
        let token = self.tokens[at].clone();
        let name = token.text.as_str();
        if KEYWORDS.contains(&name) || self.taken.contains(&at) {
            return;
        }
        let previous = at.checked_sub(1).map(|p| self.tokens[p].clone());
        let next = self.tokens.get(at + 1).cloned();
        if previous
            .as_ref()
            .is_some_and(|p| p.sym("::") || p.word("goto"))
            || next.as_ref().is_some_and(|n| n.sym("::"))
        {
            return;
        }
        if let Some(previous) = previous.as_ref().filter(|p| p.sym(".") || p.sym(":")) {
            self.field(at, previous.text == ":");
            return;
        }
        if OLD_NAMES.contains(&name) {
            self.problem(
                at,
                format!(
                    "`{name}` is a name of the API that was deleted; write the scripting API's own \
                     (section 2 of the spec maps each old name)"
                ),
            );
            return;
        }
        let key = bracket == Some("{")
            && next.as_ref().is_some_and(|n| n.sym("="))
            && previous
                .as_ref()
                .is_some_and(|p| p.sym("{") || p.sym(",") || p.sym(";"));
        if key {
            if let Some(kind) = name_kind(name, "string|integer", "") {
                self.field_value(at + 2, kind);
            }
            return;
        }
        if self.local(at, name) {
            return;
        }
        let side = self.side(at);
        if !side.globals.contains(name) {
            let hint = if self.ingame[at] && self.server_locals.contains(name) {
                " (a local of the server script cannot be used inside an in-game function: \
                 pass it as an argument of `Run`)"
                    .to_owned()
            } else if self.ingame[at] && self.index.server.globals.contains(name) {
                " (it is the server's: inside an in-game function only the names of section \
                 5.2 are there)"
                    .to_owned()
            } else if self.index.natives.all.contains_key(name)
                || self.index.natives.aliases.contains_key(name)
            {
                " (a native is called as `Native.<Domain>.NAME(...)` in an in-game function, or \
                 `player.Native.<Domain>.NAME(...)` on the server)"
                    .to_owned()
            } else {
                did_you_mean(closest(name, side.globals.iter().map(String::as_str)))
            };
            self.problem(
                at,
                format!(
                    "`{name}` is not a name scripts have {}; declare it with `local` if it is \
                     the example's own{hint}",
                    side.where_()
                ),
            );
            return;
        }
        if name == "Vector3" || name == "Vector4" {
            self.position(at);
        }
    }

    /// The value of a table field from `from`, up to its `,` or `}`: any string in it is a name
    /// of `kind`.
    fn field_value(&mut self, from: usize, kind: Name) {
        let mut depth = 0usize;
        let mut at = from;
        while let Some(token) = self.tokens.get(at).cloned() {
            match (token.kind, token.text.as_str()) {
                (Tk::Sym, "(" | "{" | "[") => depth += 1,
                (Tk::Sym, ")" | "}" | "]") if depth == 0 => break,
                (Tk::Sym, ")" | "}" | "]") => depth -= 1,
                (Tk::Sym, "," | ";") if depth == 0 => break,
                (Tk::Str, text) => self.string(at, text, Some(kind)),
                _ => {}
            }
            at += 1;
        }
    }

    /// `.name` or `:name` at `at`.
    fn field(&mut self, at: usize, method: bool) {
        let name = self.tokens[at].text.clone();
        let side = self.side(at);
        let class = at
            .checked_sub(2)
            .filter(|left| self.free(*left))
            .map(|left| self.tokens[left].text.clone())
            .filter(|left| side.classes.contains_key(left));
        if method {
            if let Some(class) = &class {
                if side.member(class, &name).is_some() {
                    self.problem(
                        at,
                        format!("`{class}:{name}` is called with a dot: `{class}.{name}(...)`"),
                    );
                }
                return;
            }
            if name.starts_with(|c: char| c.is_ascii_lowercase()) {
                if !STRING_METHODS.contains(&name.as_str()) {
                    self.problem(
                        at,
                        format!("`:{name}` is no method of the API or of Lua's strings"),
                    );
                }
                return;
            }
            match side.methods.get(&name).cloned() {
                Some(candidates) => self.strings_of_call(at + 1, &name, &candidates),
                None => {
                    let hint = if side.members.contains(&name) {
                        format!(" (`{name}` is not a method: read it with a dot)")
                    } else {
                        did_you_mean(closest(&name, side.methods.keys().map(String::as_str)))
                    };
                    self.problem(
                        at,
                        format!("no class has a method `{name}` {}{hint}", side.where_()),
                    );
                }
            }
            return;
        }
        if let Some(class) = class {
            if class == "Native" && name != "Out" {
                self.native_global(at);
                return;
            }
            match side.member(&class, &name) {
                Some(Some(params)) => {
                    let params = params.clone();
                    self.strings_of_call(at + 1, &format!("{class}.{name}"), &[params]);
                }
                Some(None) => {}
                None => {
                    let view = &side.classes[&class];
                    let names = view
                        .functions
                        .keys()
                        .chain(&view.properties)
                        .map(String::as_str);
                    let hint = if side.methods.contains_key(&name) {
                        format!(" (`{name}` is a method of its objects: `object:{name}(...)`)")
                    } else {
                        did_you_mean(closest(&name, names))
                    };
                    self.problem(
                        at,
                        format!("`{class}` has no `{name}` {}{hint}", side.where_()),
                    );
                }
            }
            return;
        }
        if name == "Native" {
            self.native_of_player(at);
            return;
        }
        // A library table's field: `string.format`, `math.floor`.
        if let Some(left) = at.checked_sub(2).filter(|left| self.free(*left)) {
            let root = self.tokens[left].text.clone();
            if let Some(fields) = side.library.get(&root)
                && !fields.contains(&name)
            {
                self.problem(
                    at,
                    format!(
                        "`{root}.{name}` is not in Lua's library here{}",
                        did_you_mean(closest(&name, fields.iter().map(String::as_str)))
                    ),
                );
            }
            return;
        }
        if name.starts_with(|c: char| c.is_ascii_uppercase())
            && !side.members.contains(&name)
            && !self.own.contains(&name)
        {
            self.problem(
                at,
                format!(
                    "no class has a property or function `{name}` {}{}",
                    side.where_(),
                    did_you_mean(closest(&name, side.members.iter().map(String::as_str)))
                ),
            );
        }
    }

    /// The strings given to the call whose `(` is at `open`, if one is: each is checked against
    /// what its parameter takes, in the first of `candidates` that says.
    fn strings_of_call(&mut self, open: usize, member: &str, candidates: &[Vec<Param>]) {
        let Some(args) = call_args(&self.tokens, open) else {
            return;
        };
        for (index, (start, end)) in args.into_iter().enumerate() {
            if end != start + 1 || self.tokens[start].kind != Tk::Str {
                continue;
            }
            let kind = candidates.iter().find_map(|params| {
                params
                    .get(index)
                    .and_then(|p| name_kind(&p.name, &p.kind, member))
            });
            if let Some(kind) = kind {
                let text = self.tokens[start].text.clone();
                self.string(start, &text, Some(kind));
            }
        }
    }

    /// A string at `at`: a name rule 5 does not allow is a problem.
    fn string(&mut self, at: usize, text: &str, kind: Option<Name>) {
        if self.given.contains(text) {
            return;
        }
        let upper = text.to_ascii_uppercase();
        let lower = text.to_ascii_lowercase();
        let allowed = |kind: Name| {
            kind.allowed()
                .iter()
                .any(|name| name.eq_ignore_ascii_case(text))
        };
        let found = match kind {
            Some(kind) if !allowed(kind) => Some(kind),
            Some(_) => None,
            None if upper.starts_with("WEAPON") && !allowed(Name::Weapon) => Some(Name::Weapon),
            None if WEATHER_NAMES.contains(&text) && !allowed(Name::Weather) => Some(Name::Weather),
            None if model_like(&lower) && !allowed(Name::Model) => Some(Name::Model),
            None if text.contains('@')
                && !text.contains("://")
                && !text.contains('.')
                && !text.contains(' ')
                && !allowed(Name::Dictionary) =>
            {
                Some(Name::Dictionary)
            }
            None => None,
        };
        if let Some(kind) = found {
            self.problem(
                at,
                format!(
                    "'{text}' is a {} rule 5 of the brief does not allow: use {}",
                    kind.word(),
                    kind.allowed()
                        .iter()
                        .map(|n| format!("'{n}'"))
                        .collect::<Vec<_>>()
                        .join(" or ")
                ),
            );
            return;
        }
        if text.contains("://") {
            let ok = text
                .strip_prefix("https://example.com")
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#', ':']));
            if !ok {
                self.problem(
                    at,
                    format!("'{text}': web addresses are https://example.com/... (10.1, rule 5)"),
                );
            }
        }
    }

    /// `Vector3(x, y, z)` at `at` with three numbers: a position farther than 30 m from the one
    /// rule 5 allows (and not a small offset) is a problem.
    fn position(&mut self, at: usize) {
        let Some(args) = call_args(&self.tokens, at + 1) else {
            return;
        };
        let number = |(start, end): (usize, usize)| -> Option<f64> {
            let tokens = &self.tokens[start..end];
            match tokens {
                [n] if n.kind == Tk::Num => n.text.parse().ok(),
                [minus, n] if minus.sym("-") && n.kind == Tk::Num => {
                    n.text.parse::<f64>().ok().map(|v| -v)
                }
                _ => None,
            }
        };
        let values: Option<Vec<f64>> = args.iter().take(3).map(|a| number(*a)).collect();
        let Some(values) = values.filter(|v| v.len() == 3) else {
            return;
        };
        let length = values.iter().map(|v| v * v).sum::<f64>().sqrt();
        let distance = values
            .iter()
            .zip(PLACE)
            .map(|(v, p)| (v - p) * (v - p))
            .sum::<f64>()
            .sqrt();
        if length > 100.0 && distance > NEAR {
            self.problem(
                at,
                format!(
                    "this position is {distance:.0} m from Vector3(-990.0, -2700.0, 20.0); rule 5 \
                     of the brief allows points within 30 m of it"
                ),
            );
        }
    }

    /// `Native.<Domain>.<NAME>(...)` at the domain's `at`: in an in-game function only.
    fn native_global(&mut self, at: usize) {
        let domain = self.tokens[at].text.clone();
        let named = self.tokens.get(at + 1).is_some_and(|t| t.sym("."))
            && self.tokens.get(at + 2).is_some_and(|t| t.kind == Tk::Name);
        if !self.ingame[at] {
            let name = if named {
                self.tokens[at + 2].text.clone()
            } else {
                "NAME".into()
            };
            self.problem(
                at,
                format!(
                    "natives run in a player's game: on the server use \
                     `player.Native.{domain}.{name}(...)`, or call it inside an in-game function"
                ),
            );
            if named {
                self.taken.insert(at + 2);
            }
            return;
        }
        if named {
            self.taken.insert(at + 2);
            self.native_call(at, &domain, at + 2);
        } else {
            self.domain(at, &domain);
        }
    }

    /// `x.Native[.Await].<Domain>.<NAME>(...)` at `Native`'s `at`: on the server only.
    fn native_of_player(&mut self, at: usize) {
        if self.ingame[at] {
            self.problem(
                at,
                "inside an in-game function a native is called as `Native.<Domain>.NAME(...)`"
                    .into(),
            );
            return;
        }
        let mut j = at + 1;
        let field = |j: usize| {
            self.tokens.get(j).is_some_and(|t| t.sym("."))
                && self.tokens.get(j + 1).is_some_and(|t| t.kind == Tk::Name)
        };
        if field(j) && self.tokens[j + 1].text == "Await" {
            self.taken.insert(j + 1);
            j += 2;
        }
        if !field(j) {
            return;
        }
        let domain = self.tokens[j + 1].text.clone();
        self.taken.insert(j + 1);
        if !field(j + 2) {
            self.domain(j + 1, &domain);
            return;
        }
        self.taken.insert(j + 3);
        self.native_call(j + 1, &domain, j + 3);
    }

    /// Whether `domain` is one; a problem when not.
    fn domain(&mut self, at: usize, domain: &str) -> bool {
        if self.index.natives.domains.contains_key(domain) {
            return true;
        }
        let hint = did_you_mean(closest(domain, self.index.natives.domains.keys().copied()));
        self.problem(at, format!("there is no native domain `{domain}`{hint}"));
        false
    }

    /// The native `name` of `domain` (its name's token at `at`), and its call's arguments.
    fn native_call(&mut self, domain_at: usize, domain: &str, at: usize) {
        if !self.domain(domain_at, domain) {
            return;
        }
        let name = self.tokens[at].text.clone();
        let natives = self.index.natives.domains[domain].clone();
        let Some(native) = natives.get(name.as_str()).copied() else {
            let text = if let Some(other) = self.index.natives.all.get(name.as_str()) {
                if other.refused.is_some() {
                    format!(
                        "`{name}` cannot be called (it is refused: {})",
                        other.refused.as_deref().unwrap_or_default()
                    )
                } else {
                    format!(
                        "`{name}` is in `Native.{}`, not `Native.{domain}`",
                        other.domain
                    )
                }
            } else if let Some(other) = self.index.natives.aliases.get(name.as_str()) {
                format!(
                    "`{name}` is an older name of `{}` (in `Native.{}`): only a native's current \
                     name can be called",
                    other.name, other.domain
                )
            } else {
                format!(
                    "`Native.{domain}` has no `{name}`{}",
                    did_you_mean(closest(&name, natives.keys().copied()))
                )
            };
            self.problem(at, text);
            return;
        };
        let Some(args) = call_args(&self.tokens, at + 1) else {
            return;
        };
        let wanted = native.params.len();
        let vectors = native.params.iter().filter(|p| p.kind == "Vector3").count();
        let given = args.len();
        let fits = given >= wanted && (given - wanted) % 2 == 0 && (given - wanted) / 2 <= vectors;
        if !fits {
            let names: Vec<&str> = native.params.iter().map(|p| p.name.as_str()).collect();
            self.problem(
                at,
                format!(
                    "`Native.{domain}.{name}` takes {wanted} argument{} ({}), not {given}",
                    if wanted == 1 { "" } else { "s" },
                    if names.is_empty() {
                        "none".to_owned()
                    } else {
                        names.join(", ")
                    }
                ),
            );
            return;
        }
        if given != wanted {
            return;
        }
        for (param, (start, end)) in native.params.iter().zip(args) {
            if end == start + 1 && self.tokens[start].kind == Tk::Str {
                let kind = name_kind(&param.name, &param.kind, &name);
                let text = self.tokens[start].text.clone();
                self.string(start, &text, kind);
            }
        }
    }
}

/// A model's name, by its look: `prop_...`, `s_m_y_...`.
fn model_like(text: &str) -> bool {
    let simple = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    if !simple(text) {
        return false;
    }
    if text.starts_with("prop_") {
        return true;
    }
    let parts: Vec<&str> = text.split('_').collect();
    parts.len() >= 3 && (1..=3).contains(&parts[0].len()) && matches!(parts[1], "m" | "f")
}

/// Whether `text` names another platform.
fn names_platform(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    PLATFORMS.into_iter().find(|word| {
        lower.match_indices(word).any(|(at, _)| {
            let before = lower[..at].chars().next_back();
            let after = lower[at + word.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    })
}

/// The problems of one example, without starting it.
fn check_one(index: &Index, given: BTreeSet<String>, example: &Example) -> Vec<String> {
    let mut problems = Vec::new();
    if example.title.trim().is_empty() {
        problems.push("it has no title".to_owned());
    }
    if example.lua.trim().is_empty() {
        problems.push("it has no `lua` (an example still to be written is `todo = true`)".into());
        return problems;
    }
    let lua = romevi_script::mlua::Lua::new();
    if let Err(error) = lua.load(&example.lua).set_name("=example").into_function() {
        problems.push(format!("it is not Lua that parses: {error}"));
        return problems;
    }
    for text in [&example.title, &example.lua]
        .into_iter()
        .chain(example.page.as_ref())
    {
        if let Some(word) = names_platform(text) {
            problems.push(format!(
                "it names another platform (`{word}`); examples never do (10.1, rule 9)"
            ));
        }
    }
    if example.lua.to_lowercase().contains("your code here") {
        problems.push("it says \"your code here\"; every example is whole (10.1, rule 2)".into());
    }
    if let Some(page) = &example.page {
        for word in OLD_PAGE {
            if page.contains(word) {
                problems.push(format!(
                    "its page uses `{word}`; a page talks to the server through `Nui` only \
                     (10.1, rule 11)"
                ));
            }
        }
    }
    let (tokens, comments) = lex(&example.lua);
    for (line, comment) in &comments {
        if comment.contains("...") || comment.contains('\u{2026}') {
            problems.push(format!(
                "line {line}: the comment stands for code that is not there; every example is \
                 whole (10.1, rule 2)"
            ));
        }
    }
    let mut ingame = vec![false; tokens.len()];
    for at in 0..tokens.len() {
        if tokens[at].word("InGameFunction")
            && tokens.get(at + 1).is_some_and(|t| t.sym("("))
            && tokens.get(at + 2).is_some_and(|t| t.word("function"))
            && let Some(end) = block_end(&tokens, at + 2)
        {
            for flag in &mut ingame[at + 2..=end] {
                *flag = true;
            }
        }
    }
    let lines = example.lua.lines().filter(|l| !l.trim().is_empty()).count();
    let most = if ingame.contains(&true) { 16 } else { 12 };
    if !(3..=most).contains(&lines) {
        problems.push(format!(
            "it has {lines} lines; an example has 3 to 12 (16 with an in-game function) \
             (10.1, rule 3)"
        ));
    }
    let identifier = |text: &str| {
        text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    let own: BTreeSet<String> = tokens
        .iter()
        .enumerate()
        .filter(|(at, token)| match token.kind {
            Tk::Str => identifier(&token.text),
            Tk::Name => tokens.get(at + 1).is_some_and(|next| next.sym("=")),
            _ => false,
        })
        .map(|(_, token)| token.text.clone())
        .collect();
    let server_locals = declared(&tokens, |at| !ingame[at]);
    let ingame_locals = declared(&tokens, |at| ingame[at]);
    let mut check = Check {
        index,
        given,
        tokens,
        ingame,
        server_locals,
        ingame_locals,
        taken: BTreeSet::new(),
        own,
        problems: Vec::new(),
    };
    check.run();
    for problem in check.problems {
        if !problems.contains(&problem) {
            problems.push(problem);
        }
    }
    problems
}

/// What breaks the brief in `example` of the entry `id`, without starting it.
pub fn check_example(reference: &Reference, id: &str, example: &Example) -> Vec<String> {
    let index = Index::new(reference);
    let given = entries(&reference.api)
        .get(id)
        .map(|entry| given_names(&entry.text))
        .unwrap_or_default();
    check_one(&index, given, example)
}

// ---------------------------------------------------------------------------------------------
// Every example.

/// Check the examples `reference` read; start each as a resource when `start`; list the
/// missing ids of the examples files `homes` (every file when none).
pub fn check(
    reference: &Reference,
    start: bool,
    homes: Option<&BTreeSet<String>>,
) -> anyhow::Result<Report> {
    let index = Index::new(reference);
    let entries = entries(&reference.api);
    let mut report = Report::default();
    let mut scripts: Vec<(String, String)> = Vec::new();
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for file in &reference.examples {
        for (id, example) in &file.examples {
            let what = format!("{}: `{id}` \"{}\"", file.path, example.title.trim());
            let Some(entry) = entries.get(id) else {
                continue; // the reference's build named it already
            };
            match (&entry.home, &entry.domain) {
                (Some(home), _) if *home != file.path => report.problems.push(format!(
                    "{what}: its example goes in {home}, beside its entry"
                )),
                (None, Some(domain)) => {
                    let stem = file
                        .path
                        .strip_prefix(NATIVE_EXAMPLES)
                        .and_then(|rest| rest.strip_prefix('/'))
                        .and_then(|rest| rest.strip_suffix(".toml"))
                        .map(|stem| stem.split('-').next().unwrap_or_default());
                    if stem != Some(domain.to_ascii_lowercase().as_str()) {
                        report.problems.push(format!(
                            "{what}: a native's example goes in {NATIVE_EXAMPLES}/{}.toml (its \
                             domain's file)",
                            domain.to_ascii_lowercase()
                        ));
                    }
                }
                _ => {}
            }
            *seen.entry(id).or_default() += 1;
            if seen[id.as_str()] == 2 {
                report.problems.push(format!(
                    "{what}: `{id}` has more than one example; the brief asks for one (10.1, \
                     rule 1)"
                ));
            }
            if example.todo {
                if !example.lua.trim().is_empty() {
                    report.problems.push(format!(
                        "{what}: it has its `lua` and still says `todo = true`: remove the todo"
                    ));
                } else {
                    report.todo.push((file.path.clone(), id.clone()));
                }
                continue;
            }
            report.checked += 1;
            for problem in check_one(&index, given_names(&entry.text), example) {
                report.problems.push(format!("{what}: {problem}"));
            }
            scripts.push((what, example.lua.clone()));
        }
    }
    if start && !scripts.is_empty() {
        let lua: Vec<String> = scripts.iter().map(|(_, lua)| lua.clone()).collect();
        let results = romevi_server::surface::start_scripts(&lua)?;
        for ((what, _), result) in scripts.iter().zip(results) {
            if let Some(why) = result {
                report.problems.push(format!(
                    "{what}: it does not start as a resource (manifest `script 'server.lua'`) \
                     without an error: {why}"
                ));
            }
        }
    }
    report.missing = missing(&reference.api, &entries)
        .into_iter()
        .filter(|(home, _)| homes.is_none_or(|homes| homes.contains(home)))
        .collect();
    Ok(report)
}

/// The ids rule 4 wants an example of that have none: `(file, id)`, by file.
fn missing(api: &Api, entries: &BTreeMap<String, Entry>) -> Vec<(String, String)> {
    let mut ids: Vec<(&str, bool)> = Vec::new();
    for class in &api.classes {
        ids.push((&class.id, !class.examples.is_empty()));
        for member in class.functions.iter().chain(&class.methods) {
            ids.push((&member.id, !member.examples.is_empty()));
        }
        for hook in &class.hooks {
            ids.push((&hook.id, !hook.examples.is_empty()));
        }
    }
    let mut missing: Vec<(String, String)> = ids
        .into_iter()
        .filter(|(id, has)| !has && !WITHOUT_EXAMPLE.contains(id))
        .filter_map(|(id, _)| {
            let entry = entries.get(id)?;
            entry
                .required
                .then(|| (entry.home.clone().unwrap_or_default(), id.to_owned()))
        })
        .collect();
    missing.sort();
    missing.dedup();
    missing
}

/// Every id rule 4 wants an example of, with its file: `(file, id)`.
pub fn required(api: &Api) -> Vec<(String, String)> {
    let entries = entries(api);
    let mut all: Vec<(String, String)> = entries
        .iter()
        .filter(|(_, e)| e.required)
        .map(|(id, e)| (e.home.clone().unwrap_or_default(), id.clone()))
        .collect();
    all.sort();
    all
}

/// The whole check, as `--check` and the crate's test run it: every examples file, each example
/// started.
pub fn check_all(root: &std::path::Path) -> anyhow::Result<Report> {
    romevi_server::log::silence();
    let reference = crate::build::reference(root, None)?;
    check(&reference, true, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lua_is_read_as_tokens() {
        let (tokens, comments) = lex("local a = 'x' .. [[y\nz]] -- note\nprint(a, 1.5e+3, ...)");
        let texts: Vec<&str> = tokens.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "local", "a", "=", "x", "..", "y\nz", "print", "(", "a", ",", "1.5e+3", ",", "...",
                ")"
            ]
        );
        assert_eq!(tokens[6].line, 3);
        assert_eq!(comments, [(2, " note".to_owned())]);
    }

    #[test]
    fn calls_are_split_into_arguments() {
        let (tokens, _) = lex("f(a, g(b, c), function(x, y) local p, q = 1, 2 end, { 1, 2 })");
        let args = call_args(&tokens, 1).unwrap();
        assert_eq!(args.len(), 4);
        let (tokens, _) = lex("f()");
        assert!(call_args(&tokens, 1).unwrap().is_empty());
    }

    #[test]
    fn names_rule_5_does_not_allow_are_found() {
        assert!(model_like("prop_bench_01") && model_like("s_m_y_cop_01"));
        assert!(!model_like("my_value") && !model_like("airbus_x"));
        assert_eq!(
            names_platform(concat!("Works like on Five", "M")),
            Some(concat!("five", "m"))
        );
        assert_eq!(names_platform("GTA VI natives"), None);
        assert_eq!(names_platform("innovation"), None);
        assert!(given_names("The weather's name (`'CLEAR'`, `'RAIN'`)").contains("RAIN"));
    }
}
