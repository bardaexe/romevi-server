// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the files of a configuration say, one statement at a time, in the order it counts:
//! what the server takes at start, and what the console's `exec` takes on a running server.
use super::{EventZone, occluder::OccluderLine, problems::Spot, registry::Setting};
use romevi_script::ace::Change;
use std::{collections::BTreeMap, net::SocketAddr, rc::Rc};

/// One thing a file says, and where.
#[derive(Clone, Debug)]
pub(crate) struct Statement {
    pub(crate) spot: Spot,
    pub(crate) says: Says,
}

/// What a file says. Every value is one its key takes.
#[derive(Clone, Debug)]
pub(crate) enum Says {
    /// A setting's text, as the console writes it.
    Setting(&'static Setting, String),
    /// A variable for resources; `secret` when it is from secrets.toml.
    Variable {
        name: String,
        value: String,
        secret: bool,
    },
    Name(String),
    Slots(usize),
    Listen(SocketAddr),
    BlockedName(String),
    /// A resource or a `[category]` to start.
    Start(String),
    Permission(Change),
    Occluder(OccluderLine),
    EventZone(EventZone),
}

impl Says {
    /// The key it replaces an earlier value of; none for what adds up.
    fn replaces(&self) -> Option<String> {
        match self {
            Self::Setting(setting, _) => Some(setting.place.to_string()),
            Self::Variable { name, .. } => Some(format!("variables.{name}")),
            Self::Name(_) => Some("server.name".to_owned()),
            Self::Slots(_) => Some("server.max_players".to_owned()),
            Self::Listen(_) => Some("network.listen".to_owned()),
            Self::Occluder(line) => Some(format!("visibility.occluders.{}", line.name)),
            Self::EventZone(zone) => Some(format!("world_events.free_zones.{}", zone.name)),
            Self::BlockedName(_) | Self::Start(_) | Self::Permission(_) => None,
        }
    }

    /// The key of the reader's own it is read from when the server starts only, if it is.
    pub(crate) fn start_only(&self) -> Option<&'static str> {
        match self {
            Self::Setting(setting, _) => {
                (setting.when == super::When::Start).then_some(setting.name)
            }
            Self::Listen(_) => Some("network.listen"),
            Self::BlockedName(_) => Some("players.blocked_names"),
            _ => None,
        }
    }
}

/// The statements that count: of those that give one key a value, the last.
pub(crate) fn last_of_each(statements: Vec<Statement>) -> Vec<Statement> {
    let mut last: BTreeMap<String, usize> = BTreeMap::new();
    for (index, statement) in statements.iter().enumerate() {
        if let Some(key) = statement.says.replaces() {
            last.insert(key, index);
        }
    }
    let counts = |index: usize, statement: &Statement| {
        let key = statement.says.replaces();
        key.is_none_or(|key| last.get(&key) == Some(&index))
    };
    let numbered = statements.into_iter().enumerate();
    numbered
        .filter(|(index, statement)| counts(*index, statement))
        .map(|(_, statement)| statement)
        .collect()
}

/// The keys one file replaced of another.
struct Replaced {
    file: Rc<str>,
    earlier: Rc<str>,
    keys: Vec<String>,
}

/// Which file replaced what another file said, one line for each two files, naming the keys.
pub(crate) fn replaced(statements: &[Statement]) -> Vec<String> {
    let mut said: BTreeMap<String, Rc<str>> = BTreeMap::new();
    let mut found: Vec<Replaced> = Vec::new();
    for statement in statements {
        let Some(key) = statement.says.replaces() else {
            continue;
        };
        let file = Rc::clone(&statement.spot.file);
        let Some(earlier) = said.insert(key.clone(), Rc::clone(&file)) else {
            continue;
        };
        if earlier == file {
            continue;
        }
        let same = |known: &&mut Replaced| known.file == file && known.earlier == earlier;
        match found.iter_mut().find(same) {
            Some(known) => known.keys.push(key),
            None => found.push(Replaced {
                file,
                earlier,
                keys: vec![key],
            }),
        }
    }
    found
        .iter()
        .map(|found| {
            let keys = found.keys.join(", ");
            format!(
                "{} replaces what {} says of {keys}",
                found.file, found.earlier
            )
        })
        .collect()
}
