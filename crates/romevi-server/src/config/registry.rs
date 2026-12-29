// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The one table of server.toml and the console: every command and every setting, declared once
//! as data.
//!
//! A command is declared in the table of its group (`console/commands/`); a setting by the
//! module that owns it, as a [`Setting`] value with its [`Place`] in server.toml; the few keys
//! of server.toml that are neither in `keys`. The composition root lists every table and every
//! module's settings once, in a [`Registry`]; the reader of server.toml, the console (`help`,
//! `set`, completion), `Server.GetSetting`, the reference and the JSON schema all read that
//! list. So `config` knows no feature: it is given the list.
use super::keys::FileKey;
use crate::log::Level;
use anyhow::bail;
use romevi_script::{CommandOption, CommandParam, CommandSpec, ParamKind};

/// The longest a time setting may be, in seconds: a week.
pub const MAX_SECONDS: u64 = 7 * 24 * 60 * 60;

/// When a setting or a key may be changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// Read from the files when the server starts only: a change needs a restart.
    Start,
    /// Also changed on the console, where it counts at once.
    Live,
}

/// Who runs a console command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
    /// The console itself.
    Here,
    /// The resource worker (resources and moderation).
    Resources,
}

/// One argument of a command.
#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub name: &'static str,
    pub kind: ParamKind,
    pub optional: bool,
    pub help: &'static str,
    /// The only words it takes, when not empty.
    pub choices: &'static [&'static str],
}

impl Param {
    /// An argument of `kind`.
    pub const fn new(
        name: &'static str,
        kind: ParamKind,
        optional: bool,
        help: &'static str,
    ) -> Self {
        Self {
            name,
            kind,
            optional,
            help,
            choices: &[],
        }
    }

    /// A word that is one of `choices`.
    pub const fn choice(
        name: &'static str,
        choices: &'static [&'static str],
        optional: bool,
        help: &'static str,
    ) -> Self {
        Self {
            name,
            kind: ParamKind::String,
            optional,
            help,
            choices,
        }
    }

    fn spec(&self) -> CommandParam {
        CommandParam {
            name: self.name.into(),
            help: Some(self.help.into()),
            kind: self.kind,
            optional: self.optional,
            choices: self
                .choices
                .iter()
                .map(|choice| (*choice).to_owned())
                .collect(),
        }
    }
}

/// A command of the server's console.
#[derive(Clone, Copy, Debug)]
pub struct Command {
    pub name: &'static str,
    /// Other names the console takes for it.
    pub aliases: &'static [&'static str],
    /// Where the console's `help` lists it: Server, Players, Permissions, Resources, Settings.
    pub group: &'static str,
    /// One line: what it does.
    pub help: &'static str,
    pub params: &'static [Param],
    pub runs: Runs,
}

impl Command {
    /// How the console parses, completes and explains it.
    pub fn spec(&self) -> CommandSpec {
        CommandSpec {
            help: Some(self.help.into()),
            params: self.params.iter().map(Param::spec).collect(),
            options: Vec::<CommandOption>::new(),
        }
    }

    /// Whether `name` (any case, a leading `/` allowed) is this command or one of its aliases.
    pub fn is_named(&self, name: &str) -> bool {
        let name = name.trim_start_matches('/');
        self.name.eq_ignore_ascii_case(name)
            || self
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(name))
    }
}

/// The commands declared in one file, and that file.
#[derive(Clone, Copy, Debug)]
pub struct Table {
    /// The source file, as `file!()` gives it.
    pub defined_in: &'static str,
    pub commands: &'static [Command],
}

/// What a setting takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Takes {
    /// A number from the first to the second, decimals allowed; the unit, if any (` seconds`).
    Number(f64, f64, &'static str),
    /// A whole number from the first to the second.
    Whole(u64, u64, &'static str),
    /// `on` or `off` (also `1`/`0`, `true`/`false`, `yes`/`no`).
    Switch,
    /// One of these words, in any case (where `on` or `off` is one of them, also its other
    /// spellings: `1`/`0`, `true`/`false`, `yes`/`no`).
    Choice(&'static [&'static str]),
    /// Text the owning module checks itself.
    Text,
    /// Up to this many words without white space inside, written with white space between them.
    List { most: usize },
    /// Up to this many places, `x y z` or `x y z heading` (degrees), written with commas
    /// between them.
    Points { most: usize },
}

/// Where a setting is written in server.toml: its table (nested tables joined by dots, as in
/// `anticheat.categories`; empty for the file's root) and its key there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub table: &'static str,
    pub key: &'static str,
}

/// The place `key` of `table`.
pub const fn place(table: &'static str, key: &'static str) -> Place {
    Place { table, key }
}

impl std::fmt::Display for Place {
    /// `table.key`, or the key alone at the root.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.table.is_empty() {
            formatter.write_str(self.key)
        } else {
            write!(formatter, "{}.{}", self.table, self.key)
        }
    }
}

/// What is left of `name` after `prefix`, when it begins with it: for the places of settings
/// that a loop makes from a list of names.
pub(crate) const fn after_prefix(name: &'static str, prefix: &str) -> Option<&'static str> {
    if name.len() <= prefix.len() {
        return None;
    }
    let (start, rest) = name.split_at(prefix.len());
    if same_text(start, prefix) {
        Some(rest)
    } else {
        None
    }
}

/// What is left of `name` before `suffix`, when it ends with it.
pub(crate) const fn before_suffix(name: &'static str, suffix: &str) -> Option<&'static str> {
    if name.len() <= suffix.len() {
        return None;
    }
    let (rest, end) = name.split_at(name.len() - suffix.len());
    if same_text(end, suffix) {
        Some(rest)
    } else {
        None
    }
}

/// `one == other`, in a `const fn`.
pub(crate) const fn same_text(one: &str, other: &str) -> bool {
    let (one, other) = (one.as_bytes(), other.as_bytes());
    if one.len() != other.len() {
        return false;
    }
    let mut index = 0;
    while index < one.len() {
        if one[index] != other[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// What a setting is when nothing sets it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    Whole(u64),
    Switch(bool),
    /// One of the words of a [`Takes::Choice`].
    Word(&'static str),
    /// The text of a [`Takes::Text`].
    Text(&'static str),
    /// The words of a [`Takes::List`].
    List(&'static [&'static str]),
    /// Nothing: the setting is off, or the server has no default for it.
    Unset,
}

impl Value {
    /// As the console writes it.
    pub fn shown(&self) -> Option<String> {
        match *self {
            Value::Number(number) => Some(number.to_string()),
            Value::Whole(number) => Some(number.to_string()),
            Value::Switch(on) => Some(if on { "on" } else { "off" }.to_owned()),
            Value::Word(word) | Value::Text(word) => Some(word.to_owned()),
            Value::List(words) => Some(words.join(" ")),
            Value::Unset => None,
        }
    }
}

/// A setting: its key in server.toml, and `set <name> <value>` on the console when it is live.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setting {
    /// The console's name, which resources read with `Server.GetSetting`.
    pub name: &'static str,
    /// Where server.toml has it.
    pub place: Place,
    pub takes: Takes,
    pub default: Value,
    /// The module that declares it and reads it (`module_path!()`).
    pub owner: &'static str,
    pub when: When,
    /// Whether its value is kept with the variables, which resources read with
    /// `Server.GetSetting` and the owning module reads when it is used; otherwise the server
    /// keeps it itself (in [`super::Settings`]).
    pub variable: bool,
    /// Read from secrets.toml only: refused in every other file, and its value is never shown.
    pub secret: bool,
}

impl Setting {
    /// A variable setting that counts at once, declared by `owner`.
    pub const fn live(
        name: &'static str,
        place: Place,
        takes: Takes,
        default: Value,
        owner: &'static str,
    ) -> Self {
        Self {
            name,
            place,
            takes,
            default,
            owner,
            when: When::Live,
            variable: true,
            secret: false,
        }
    }

    /// A setting read when the server starts only, declared by `owner`.
    pub const fn start(
        name: &'static str,
        place: Place,
        takes: Takes,
        default: Value,
        owner: &'static str,
    ) -> Self {
        Self {
            when: When::Start,
            variable: false,
            ..Self::live(name, place, takes, default, owner)
        }
    }

    /// The same setting, kept by the server itself and not with the variables.
    pub const fn not_a_variable(self) -> Self {
        Self {
            variable: false,
            ..self
        }
    }

    /// The same setting, read from secrets.toml only.
    pub const fn secret(self) -> Self {
        Self {
            secret: true,
            ..self
        }
    }

    /// Whether `value` is one this setting takes; the error says what it takes.
    pub fn check(&self, value: &str) -> anyhow::Result<()> {
        let (name, value) = (self.name, value.trim());
        match self.takes {
            Takes::Number(low, high, unit) => match value.parse::<f64>() {
                Ok(n) if n.is_finite() && (low..=high).contains(&n) => Ok(()),
                _ => bail!("{name} must be {low} to {high}{unit}"),
            },
            Takes::Whole(low, high, unit) => match value.parse::<u64>() {
                Ok(n) if (low..=high).contains(&n) => Ok(()),
                _ => bail!("{name} must be a whole number, {low} to {high}{unit}"),
            },
            Takes::Switch if super::switch(value).is_some() => Ok(()),
            Takes::Switch => bail!("{name} must be on or off"),
            Takes::Choice(words) if choice(words, value).is_some() => Ok(()),
            Takes::Choice(words) => bail!("{name} must be {}", listed(words, "or")),
            Takes::Text if super::valid_variable_value(value) => Ok(()),
            Takes::Text => bail!(
                "{name} takes up to {} characters on one line",
                super::MAX_VARIABLE_VALUE
            ),
            Takes::List { most } if value.split_whitespace().count() <= most => Ok(()),
            Takes::List { most } => bail!("{name} takes up to {most} words"),
            Takes::Points { most } => {
                let entries = || value.split(',').filter(|entry| !entry.trim().is_empty());
                if entries().count() <= most && entries().all(is_point) {
                    Ok(())
                } else {
                    bail!(
                        "{name} takes up to {most} places, x y z or x y z heading, with a comma between two"
                    )
                }
            }
        }
    }
}

/// Whether `entry` is `x y z` or `x y z heading`.
fn is_point(entry: &str) -> bool {
    let numbers = entry.split_whitespace();
    matches!(numbers.clone().count(), POINT | POINT_AND_HEADING)
        && numbers
            .into_iter()
            .all(|number| number.parse::<f32>().is_ok_and(f32::is_finite))
}

/// The numbers of a place without a heading, and with one.
const POINT: usize = 3;
const POINT_AND_HEADING: usize = 4;

/// Which of `words` a setting's `value` is ([`Takes::Choice`]).
pub(crate) fn choice(words: &[&'static str], value: &str) -> Option<&'static str> {
    let value = value.trim();
    let switched = super::switch(value).map(|on| if on { "on" } else { "off" });
    words
        .iter()
        .copied()
        .find(|word| word.eq_ignore_ascii_case(value) || switched == Some(*word))
}

/// `words` as a message lists them, `joint` before the last one: `off, log or refuse`.
pub(super) fn listed(words: &[&str], joint: &str) -> String {
    match words {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [rest @ .., last] => format!("{} {joint} {last}", rest.join(", ")),
    }
}

/// Every setting of a list of parts, in one array: `N` is [`count`] of the same parts.
pub const fn concat<const N: usize>(parts: &[&[Setting]]) -> [Setting; N] {
    let mut out = [PLACEHOLDER; N];
    let (mut part, mut at) = (0, 0);
    while part < parts.len() {
        let mut index = 0;
        while index < parts[part].len() {
            out[at] = parts[part][index];
            at += 1;
            index += 1;
        }
        part += 1;
    }
    assert!(at == N, "N is the count of the parts' settings");
    out
}

/// How many settings `parts` hold.
pub const fn count(parts: &[&[Setting]]) -> usize {
    let (mut part, mut total) = (0, 0);
    while part < parts.len() {
        total += parts[part].len();
        part += 1;
    }
    total
}

/// What [`concat`] fills an array with before it copies the parts in.
const PLACEHOLDER: Setting = Setting::live("", place("", ""), Takes::Text, Value::Unset, "");

/// Every command and every setting of the server: the one table.
#[derive(Clone, Copy, Debug)]
pub struct Registry {
    pub commands: &'static [Table],
    pub settings: &'static [&'static [Setting]],
    /// The keys of server.toml that are not settings.
    pub keys: &'static [FileKey],
}

impl Registry {
    /// Every command, table by table.
    pub fn commands(&self) -> impl Iterator<Item = &'static Command> + use<> {
        self.commands.iter().flat_map(|table| table.commands)
    }

    /// The command `name` (any case, a leading `/` allowed) or one of its aliases names.
    pub fn command(&self, name: &str) -> Option<&'static Command> {
        self.commands().find(|command| command.is_named(name))
    }

    /// Every setting, part by part.
    pub fn settings(&self) -> impl Iterator<Item = &'static Setting> + use<> {
        self.settings.iter().flat_map(|part| part.iter())
    }

    /// The setting `name` (exactly).
    pub fn setting(&self, name: &str) -> Option<&'static Setting> {
        self.settings().find(|setting| setting.name == name)
    }

    /// The setting written at `table` and `key` of server.toml.
    pub fn setting_at(&self, table: &str, key: &str) -> Option<&'static Setting> {
        self.settings()
            .find(|setting| setting.place.table == table && setting.place.key == key)
    }

    /// The reader's own key at `table` and `key` of server.toml.
    pub fn key_at(&self, table: &str, key: &str) -> Option<&'static FileKey> {
        self.keys
            .iter()
            .find(|file_key| file_key.place.table == table && file_key.place.key == key)
    }

    /// Every place of server.toml: the settings' and the reader's own keys'.
    pub fn places(&self) -> impl Iterator<Item = Place> + use<> {
        let keys = self.keys.iter().map(|key| key.place);
        self.settings().map(|setting| setting.place).chain(keys)
    }

    /// Where server.toml has what the console calls `name`.
    pub fn place_of(&self, name: &str) -> Option<Place> {
        let key = |key: &&FileKey| key.setting_name() == Some(name);
        self.setting(name)
            .map(|setting| setting.place)
            .or_else(|| self.keys.iter().find(key).map(|key| key.place))
    }

    /// Every table of server.toml, those that only hold other tables included, joined by dots.
    pub fn tables(&self) -> Vec<String> {
        let own = self.keys.iter().filter(|key| key.is_table());
        let mut tables: Vec<String> = own.map(|key| key.place.to_string()).collect();
        for place in self.places() {
            let mut table = place.table;
            while !table.is_empty() {
                tables.push(table.to_owned());
                table = table.rsplit_once('.').map_or("", |(outer, _)| outer);
            }
        }
        tables.sort();
        tables.dedup();
        tables
    }

    /// Whether server.toml has a table `name` (nested ones joined by dots).
    pub fn has_table(&self, name: &str) -> bool {
        self.tables().iter().any(|table| table == name)
    }

    /// How an owner changes what the console calls `name`, which is read only when the server
    /// starts: the file, the key and its table.
    pub fn only_at_start(&self, name: &str) -> Option<String> {
        let setting = self
            .setting(name)
            .filter(|setting| setting.when == When::Start)?;
        let file = if setting.secret {
            super::SECRETS_FILE
        } else {
            super::CONFIG_FILE
        };
        Some(format!(
            "{name} is read when the server starts; change {} under [{}] in {file} and restart",
            setting.place.key, setting.place.table
        ))
    }
}

/// The settings `config` declares itself: the log's level (the log is below everything).
pub const SETTINGS: &[Setting] = &[Setting::live(
    "verbosity",
    place("server", "verbosity"),
    Takes::Choice(&Level::NAMES),
    Value::Word(Level::Info.name()),
    module_path!(),
)
.not_a_variable()];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::REGISTRY;
    use std::collections::BTreeSet;

    #[test]
    fn every_place_is_one_setting_s_or_one_key_s() {
        let mut seen = BTreeSet::new();
        for place in REGISTRY.places() {
            assert!(!place.key.is_empty() && seen.insert(place), "{place}");
        }
        // No key has the name of a table in its own table.
        let tables: BTreeSet<&str> = seen.iter().map(|place| place.table).collect();
        for place in &seen {
            assert!(!tables.contains(place.to_string().as_str()), "{place}");
        }
    }

    #[test]
    fn a_secret_is_read_at_start_and_never_a_variable() {
        let secrets: Vec<_> = REGISTRY
            .settings()
            .filter(|setting| setting.secret)
            .collect();
        assert_eq!(secrets.len(), 3);
        for setting in secrets {
            assert!(
                setting.when == When::Start && !setting.variable,
                "{}",
                setting.name
            );
        }
    }

    #[test]
    fn every_default_is_a_value_its_setting_takes() {
        for setting in REGISTRY.settings() {
            if let Some(default) = setting.default.shown() {
                setting.check(&default).unwrap();
            }
        }
    }

    #[test]
    fn a_setting_says_what_it_takes() {
        let refused = |name: &str, value: &str| {
            let setting = REGISTRY.setting(name).unwrap();
            setting.check(value).unwrap_err().to_string()
        };
        assert_eq!(
            refused("hit_cover", "on"),
            "hit_cover must be off, log or refuse"
        );
        assert_eq!(
            refused("sv_updatechannel", "alpha"),
            "sv_updatechannel must be release or dev"
        );
        assert_eq!(
            refused("verbosity", "loud"),
            "verbosity must be error, warn, info, debug or trace"
        );
        assert_eq!(
            refused("sv_stun", "a:1 b:1 c:1 d:1 e:1"),
            "sv_stun takes up to 4 words"
        );
        for wrong in ["1 2", "1 2 3 4 5", "1 2 x", "1 2 inf"] {
            assert!(refused("death_respawn_points", wrong).contains("x y z heading"));
        }
        let points = REGISTRY.setting("death_respawn_points").unwrap();
        points.check("1 2 3 180, -7.5 8 9,").unwrap();
    }

    #[test]
    fn a_place_made_from_a_name_drops_what_its_table_says() {
        assert_eq!(after_prefix("unlock_hair", "unlock_"), Some("hair"));
        assert_eq!(after_prefix("unlock_", "unlock_"), None);
        assert_eq!(before_suffix("trunk_prompt", "_prompt"), Some("trunk"));
        assert_eq!(before_suffix("prompt", "_prompt"), None);
        let place_of = |name| REGISTRY.place_of(name).unwrap().to_string();
        assert_eq!(place_of("unlock_hair"), "unlocks.hair");
        assert_eq!(place_of("money_hud"), "hud.money");
        assert_eq!(place_of("death_system"), "death.enabled");
        assert_eq!(place_of("combat_roll"), "game.combat_roll");
        assert_eq!(place_of("sv_maxclients"), "server.max_players");
        assert_eq!(REGISTRY.place_of("no_such_name"), None);
    }
}
