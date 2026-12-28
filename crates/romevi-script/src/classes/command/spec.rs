// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a command takes, as `Command.Register`'s options describe it: a line of help, its
//! arguments in order and its `--options`. The server console shows it in completion and
//! `help`, and the command is refused with its usage when the words do not fit; the handler
//! gets each argument as its param's type declares (`classes/command.rs`).
//!
//! ```lua
//! Command.Register('heal', function(player, args, raw, options) ... end, {
//!     restricted = true,
//!     help = 'Heal a player',
//!     params = {
//!         { name = 'player', type = 'player', help = 'Who to heal' },
//!         { name = 'amount', type = 'integer', optional = true },
//!     },
//!     options = {
//!         { name = 'silent', help = 'Do not tell them' },
//!         { name = 'reason', value = 'text', help = 'Shown to them' },
//!     },
//! })
//! ```
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_PARAMS: usize = 16;
const MAX_OPTIONS: usize = 16;
const MAX_CHOICES: usize = 32;
const MAX_HELP: usize = 200;
/// The longest name of a parameter or an option.
const MAX_WORD: usize = 32;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct CommandSpec {
    /// One line: what the command does.
    #[serde(default)]
    pub help: Option<String>,
    /// Its arguments, in order: required ones first.
    #[serde(default)]
    pub params: Vec<CommandParam>,
    /// `--name` flags, or `--name value` when `value` names what follows.
    #[serde(default)]
    pub options: Vec<CommandOption>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CommandParam {
    pub name: String,
    #[serde(default)]
    pub help: Option<String>,
    #[serde(rename = "type", default)]
    pub kind: ParamKind,
    #[serde(default)]
    pub optional: bool,
    /// The only words it takes, when given.
    #[serde(default)]
    pub choices: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ParamKind {
    /// One word.
    #[default]
    String,
    /// The rest of the line, spaces and all (last only).
    Text,
    /// A number: an integer when the word is a whole one.
    Number,
    /// A whole number.
    Integer,
    /// A connected player's id.
    Player,
    /// A resource's name.
    Resource,
    /// true or false (also on/off, yes/no, 1/0).
    Boolean,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CommandOption {
    pub name: String,
    #[serde(default)]
    pub help: Option<String>,
    /// What follows it (`--reason <text>`); none for a plain flag.
    #[serde(default)]
    pub value: Option<String>,
}

/// The words a command was given, its options taken out.
#[derive(Debug, Default, PartialEq)]
pub struct Parsed {
    pub args: Vec<String>,
    /// A flag's value is `None`.
    pub options: BTreeMap<String, Option<String>>,
}

/// The words of `line`, each with the byte where it starts.
fn words_at(line: &str) -> Vec<(usize, &str)> {
    let mut words = Vec::new();
    let mut start = None;
    for (at, ch) in line.char_indices() {
        match (ch.is_whitespace(), start) {
            (true, Some(from)) => {
                words.push((from, &line[from..at]));
                start = None;
            }
            (false, None) => start = Some(at),
            _ => {}
        }
    }
    if let Some(from) = start {
        words.push((from, &line[from..]));
    }
    words
}

fn word(name: &str) -> bool {
    (1..=MAX_WORD).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn short(text: &Option<String>) -> bool {
    text.as_ref()
        .is_none_or(|t| t.chars().count() <= MAX_HELP && !t.chars().any(char::is_control))
}

impl CommandSpec {
    /// Refuses what the console could not show or check.
    pub fn check(&self) -> Result<(), String> {
        if !short(&self.help) {
            return Err(format!("help is at most {MAX_HELP} characters, one line"));
        }
        if self.params.len() > MAX_PARAMS || self.options.len() > MAX_OPTIONS {
            return Err(format!(
                "at most {MAX_PARAMS} params and {MAX_OPTIONS} options"
            ));
        }
        let mut optional = false;
        for (index, param) in self.params.iter().enumerate() {
            if !word(&param.name) || !short(&param.help) {
                return Err(format!(
                    "param {}: a name of letters, digits, _ or - and help of one line",
                    index + 1
                ));
            }
            if optional && !param.optional {
                return Err(format!("param {}: required params come first", param.name));
            }
            optional |= param.optional;
            if param.kind == ParamKind::Text && index + 1 != self.params.len() {
                return Err(format!("param {}: a text param comes last", param.name));
            }
            if param.choices.len() > MAX_CHOICES || param.choices.iter().any(|c| !word(c)) {
                return Err(format!(
                    "param {}: at most {MAX_CHOICES} choices, each one word",
                    param.name
                ));
            }
        }
        for option in &self.options {
            if !word(&option.name)
                || !short(&option.help)
                || option.value.as_deref().is_some_and(|v| !word(v))
            {
                return Err(format!(
                    "option {}: a name of letters, digits, _ or - and help of one line",
                    option.name
                ));
            }
        }
        Ok(())
    }

    /// `heal <player> [amount] [--silent] [--reason <text>]`.
    pub fn usage(&self, name: &str) -> String {
        let mut text = name.to_owned();
        for param in &self.params {
            let shown = if param.choices.is_empty() {
                param.name.clone()
            } else {
                param.choices.join("|")
            };
            let shown = if param.kind == ParamKind::Text {
                format!("{shown}...")
            } else {
                shown
            };
            text.push_str(&if param.optional {
                format!(" [{shown}]")
            } else {
                format!(" <{shown}>")
            });
        }
        for option in &self.options {
            match &option.value {
                Some(value) => text.push_str(&format!(" [--{} <{value}>]", option.name)),
                None => text.push_str(&format!(" [--{}]", option.name)),
            }
        }
        text
    }

    /// Takes the options out and checks the arguments against the params. `line` is what
    /// follows the command's name. A `'text'` param is the rest of the line from its first word,
    /// spaces and `--` words included, so the options come before it.
    pub fn parse(
        &self,
        name: &str,
        line: &str,
        is_player: impl Fn(u64) -> bool,
    ) -> Result<Parsed, String> {
        let usage = || format!("usage: {}", self.usage(name));
        let words = words_at(line);
        let text = self
            .params
            .last()
            .filter(|p| p.kind == ParamKind::Text)
            .map(|_| self.params.len() - 1);
        let mut parsed = Parsed::default();
        let mut index = 0;
        while index < words.len() {
            let (at, word) = words[index];
            index += 1;
            let Some(body) = word
                .strip_prefix("--")
                .filter(|b| !b.is_empty() && !self.options.is_empty())
            else {
                if text == Some(parsed.args.len()) {
                    parsed.args.push(line[at..].trim_end().to_owned());
                    break;
                }
                parsed.args.push(word.to_owned());
                continue;
            };
            let (key, inline) = match body.split_once('=') {
                Some((key, value)) => (key, Some(value)),
                None => (body, None),
            };
            let option = self
                .options
                .iter()
                .find(|o| o.name == key)
                .ok_or_else(|| format!("unknown option --{key}; {}", usage()))?;
            let value = match (&option.value, inline) {
                (None, None) => None,
                (None, Some(_)) => return Err(format!("--{key} takes no value; {}", usage())),
                (Some(_), Some(value)) => Some(value.to_owned()),
                (Some(what), None) => {
                    let (_, value) = words
                        .get(index)
                        .ok_or_else(|| format!("--{key} needs a {what}; {}", usage()))?;
                    index += 1;
                    Some((*value).to_owned())
                }
            };
            parsed.options.insert(key.to_owned(), value);
        }
        self.check_args(&parsed, &is_player, &usage)?;
        Ok(parsed)
    }

    /// Whether the words fill the parameters, where the command describes any: enough of them, not
    /// too many, each of its kind and among its choices.
    fn check_args(
        &self,
        parsed: &Parsed,
        is_player: &impl Fn(u64) -> bool,
        usage: &impl Fn() -> String,
    ) -> Result<(), String> {
        let required = self.params.iter().filter(|p| !p.optional).count();
        if parsed.args.len() < required {
            let missing = &self.params[parsed.args.len()];
            return Err(format!("missing {}; {}", missing.name, usage()));
        }
        // One that only says what it is for (`help`) takes any words, as one that says nothing.
        let described = !self.params.is_empty() || !self.options.is_empty();
        if described && parsed.args.len() > self.params.len() {
            return Err(format!("too many arguments; {}", usage()));
        }
        for (param, arg) in self.params.iter().zip(&parsed.args) {
            let fits = match param.kind {
                ParamKind::Number => arg.parse::<f64>().is_ok_and(f64::is_finite),
                ParamKind::Integer => arg.parse::<i64>().is_ok(),
                ParamKind::Player => arg.parse::<u64>().is_ok_and(is_player),
                ParamKind::Boolean => matches!(
                    arg.to_ascii_lowercase().as_str(),
                    "true" | "false" | "on" | "off" | "yes" | "no" | "1" | "0"
                ),
                ParamKind::String | ParamKind::Text | ParamKind::Resource => true,
            };
            if !fits {
                let what = match param.kind {
                    ParamKind::Number => "a number",
                    ParamKind::Integer => "a whole number",
                    ParamKind::Player => "a connected player's id",
                    _ => "true or false",
                };
                return Err(format!("{} must be {what}; {}", param.name, usage()));
            }
            if !param.choices.is_empty()
                && !param.choices.iter().any(|c| c.eq_ignore_ascii_case(arg))
            {
                return Err(format!(
                    "{} is one of {}; {}",
                    param.name,
                    param.choices.join(", "),
                    usage()
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heal() -> CommandSpec {
        CommandSpec {
            help: Some("Heal a player".into()),
            params: vec![
                CommandParam {
                    name: "player".into(),
                    help: None,
                    kind: ParamKind::Player,
                    optional: false,
                    choices: vec![],
                },
                CommandParam {
                    name: "amount".into(),
                    help: None,
                    kind: ParamKind::Number,
                    optional: true,
                    choices: vec![],
                },
            ],
            options: vec![
                CommandOption {
                    name: "silent".into(),
                    help: None,
                    value: None,
                },
                CommandOption {
                    name: "reason".into(),
                    help: None,
                    value: Some("text".into()),
                },
            ],
        }
    }

    #[test]
    fn usage_lists_params_and_options() {
        assert_eq!(
            heal().usage("heal"),
            "heal <player> [amount] [--silent] [--reason <text>]"
        );
        assert!(heal().check().is_ok());
    }

    #[test]
    fn options_come_out_and_arguments_are_checked() {
        let spec = heal();
        let online = |id| id == 3;
        let parsed = spec
            .parse("heal", "3 --silent  50 --reason fell", online)
            .unwrap();
        assert_eq!(parsed.args, ["3", "50"]);
        assert_eq!(parsed.options.get("silent"), Some(&None));
        assert_eq!(parsed.options.get("reason"), Some(&Some("fell".into())));
        assert_eq!(
            spec.parse("heal", "3 --reason=a", online).unwrap().options["reason"].as_deref(),
            Some("a")
        );
        for (line, error) in [
            ("", "missing player"),
            ("9", "player must be a connected player's id"),
            ("3 lots", "amount must be a number"),
            ("3 1 2", "too many arguments"),
            ("3 --loud", "unknown option --loud"),
            ("3 --silent=yes", "--silent takes no value"),
            ("3 --reason", "--reason needs a text"),
        ] {
            let refused = spec.parse("heal", line, online).unwrap_err();
            assert!(refused.starts_with(error), "{refused}");
            assert!(refused.ends_with(&spec.usage("heal")), "{refused}");
        }
    }

    #[test]
    fn a_text_param_is_the_rest_of_the_line() {
        let mut spec = heal();
        spec.params[1] = CommandParam {
            name: "message".into(),
            help: None,
            kind: ParamKind::Text,
            optional: true,
            choices: vec![],
        };
        let online = |id| id == 3;
        let parsed = spec
            .parse(
                "heal",
                " 3 --silent   you  fell --reason off a roof  ",
                online,
            )
            .unwrap();
        // Spaces and `--` words are the text's own once it started.
        assert_eq!(parsed.args, ["3", "you  fell --reason off a roof"]);
        assert_eq!(parsed.options.len(), 1);
        assert_eq!(parsed.options.get("silent"), Some(&None));
        assert_eq!(spec.parse("heal", "3", online).unwrap().args, ["3"]);
        assert_eq!(
            spec.parse("heal", "3 one", online).unwrap().args,
            ["3", "one"]
        );
    }

    #[test]
    fn a_command_with_help_alone_takes_any_words() {
        let spec = CommandSpec {
            help: Some("Lock a character: /jail <id>".into()),
            ..CommandSpec::default()
        };
        let parsed = spec.parse("jail", "leo --now", |_| false).unwrap();
        assert_eq!(parsed.args, ["leo", "--now"]);
        assert!(heal().parse("heal", "3 1 2", |id| id == 3).is_err());
    }

    #[test]
    fn badly_shaped_specs_are_refused() {
        let mut spec = heal();
        spec.params.swap(0, 1);
        assert!(spec.check().is_err(), "optional before required");
        let mut spec = heal();
        spec.params[0].kind = ParamKind::Text;
        assert!(spec.check().is_err(), "text not last");
        let mut spec = heal();
        spec.options[0].name = "two words".into();
        assert!(spec.check().is_err());
    }
}
