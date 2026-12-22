// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The one table of server.cfg and the console: every command and every setting, declared once
//! as data.
//!
//! A command is declared in the table of its group (`console/commands/`; the few server.cfg
//! reads at start only are [`START`] here); a setting by the module that owns it, as a
//! [`Setting`] value. The composition root lists every table and every module's settings once,
//! in a [`Registry`]; the reader of server.cfg, the console (`help`, `set`, `exec`, completion),
//! `Server.GetSetting` and the reference all read that list. So `config` knows no feature: it
//! is given the list.
use anyhow::bail;
use romevi_script::{CommandOption, CommandParam, CommandSpec, ParamKind};

/// The longest a time setting may be, in seconds: a week.
pub const MAX_SECONDS: u64 = 7 * 24 * 60 * 60;

/// When a command or a setting may be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// In server.cfg only, read when the server starts: a change needs a restart.
    Start,
    /// In server.cfg and on the console, where it counts at once.
    Live,
    /// Typed on the console (or run by a resource) only.
    Console,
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

/// A command of the server's own: a server.cfg line, a console command, or both.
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
    pub when: When,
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
}

/// What a setting is when nothing sets it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    Whole(u64),
    Switch(bool),
    /// One of the words of a [`Takes::Choice`].
    Word(&'static str),
    /// Nothing: the setting is off, or the server has no default for it.
    Unset,
}

impl Value {
    /// As server.cfg would write it.
    pub fn shown(&self) -> Option<String> {
        match *self {
            Value::Number(number) => Some(number.to_string()),
            Value::Whole(number) => Some(number.to_string()),
            Value::Switch(on) => Some(if on { "on" } else { "off" }.to_owned()),
            Value::Word(word) => Some(word.to_owned()),
            Value::Unset => None,
        }
    }
}

/// A setting: `set <name> <value>` in server.cfg, and on the console when it is live.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setting {
    pub name: &'static str,
    pub takes: Takes,
    pub default: Value,
    /// The module that declares it and reads it (`module_path!()`).
    pub owner: &'static str,
    pub when: When,
    /// Whether its value is kept with the variables, which resources read with
    /// `Server.GetSetting` and the owning module reads when it is used; otherwise the server
    /// keeps it itself (in [`super::Settings`]).
    pub variable: bool,
}

impl Setting {
    /// A variable setting that counts at once, declared by `owner`.
    pub const fn live(
        name: &'static str,
        takes: Takes,
        default: Value,
        owner: &'static str,
    ) -> Self {
        Self {
            name,
            takes,
            default,
            owner,
            when: When::Live,
            variable: true,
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
            Takes::Choice(words) => bail!("{name} must be {}", listed(words)),
            Takes::Text => Ok(()),
        }
    }
}

/// Which of `words` a setting's `value` is ([`Takes::Choice`]).
pub(crate) fn choice(words: &[&'static str], value: &str) -> Option<&'static str> {
    let value = value.trim();
    let switched = super::switch(value).map(|on| if on { "on" } else { "off" });
    words
        .iter()
        .copied()
        .find(|word| word.eq_ignore_ascii_case(value) || switched == Some(*word))
}

/// `words` as a message lists them: `off, log or refuse`.
fn listed(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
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
const PLACEHOLDER: Setting = Setting::live("", Takes::Text, Value::Unset, "");

/// Every command and every setting of the server: the one table.
#[derive(Clone, Copy, Debug)]
pub struct Registry {
    pub commands: &'static [Table],
    pub settings: &'static [&'static [Setting]],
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

    /// The server.cfg command `name` (exactly as written; aliases are the console's).
    pub fn server_cfg_command(&self, name: &str) -> Option<&'static Command> {
        self.commands()
            .find(|command| command.when != When::Console && command.name == name)
    }

    /// Whether `name` is a command or a setting read only when the server starts.
    pub fn read_at_start(&self, name: &str) -> bool {
        self.setting(name)
            .is_some_and(|setting| setting.when == When::Start)
            || self
                .commands()
                .any(|command| command.when == When::Start && command.name == name)
    }
}

/// The server.cfg lines read when the server starts and nowhere else.
pub const START: Table = Table {
    defined_in: file!(),
    commands: &[
        Command {
            name: "endpoint_add_udp",
            aliases: &[],
            group: "Server",
            help: "The address the server listens on",
            params: &[Param::new("address", ParamKind::String, false, "ip:port")],
            when: When::Start,
            runs: Runs::Here,
        },
        Command {
            name: "endpoint_add_tcp",
            aliases: &[],
            group: "Server",
            help: "The listen line's old name, used when there is no endpoint_add_udp",
            params: &[Param::new("address", ParamKind::String, false, "ip:port")],
            when: When::Start,
            runs: Runs::Here,
        },
        Command {
            name: "add_blocked_name",
            aliases: &[],
            group: "Server",
            help: "A word player names may not contain, besides the default list",
            params: &[Param::new("word", ParamKind::String, false, "One word")],
            when: When::Start,
            runs: Runs::Here,
        },
    ],
};

/// The settings the reader keeps itself: the log's level (the log is below everything).
pub const SETTINGS: &[Setting] = &[Setting {
    name: "verbosity",
    takes: Takes::Text,
    default: Value::Unset,
    owner: module_path!(),
    when: When::Live,
    variable: false,
}];
