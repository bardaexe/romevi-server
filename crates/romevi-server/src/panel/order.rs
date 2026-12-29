// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! An order from the portal: what it asks, who gave it, and whether it counts here.
use serde::Deserialize;
use serde_json::{Value, json};

use super::settings::Control;

/// What someone may do on this server through the portal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Right {
    /// See how the server is doing.
    View,
    /// See players and their notes; warn, remove and ban them.
    Players,
    /// Start and stop resources and see what they cost.
    Resources,
    /// Read the log and run any command: full control.
    Console,
    /// Read and change the files of the server's folder, and replace secrets: full control.
    Settings,
    /// Stop, start and restart the server.
    Power,
    /// Make, download, remove and put back backups.
    Backups,
    /// Set the server up from a template: full control.
    Setup,
}

impl Right {
    pub const ALL: [Self; 8] = [
        Self::View,
        Self::Players,
        Self::Resources,
        Self::Console,
        Self::Settings,
        Self::Power,
        Self::Backups,
        Self::Setup,
    ];
    /// Every right's name, in the order of [`Self::ALL`].
    pub const NAMES: [&str; 8] = [
        "view",
        "players",
        "resources",
        "console",
        "settings",
        "power",
        "backups",
        "setup",
    ];

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|right| right.name() == name)
    }

    /// The right an order of `kind` needs; none for a kind this server does not know. The part
    /// before the dot decides, so a kind added to a part needs the part's right.
    pub fn needed(kind: &str) -> Option<Self> {
        Some(match kind.split_once('.')?.0 {
            "server" => Self::View,
            "players" => Self::Players,
            // A recording's file has the scripts' names and paths in it.
            "profiler" if kind == "profiler.read" => Self::Settings,
            "resources" | "profiler" => Self::Resources,
            "console" => Self::Console,
            "files" | "secrets" => Self::Settings,
            "power" => Self::Power,
            "backups" => Self::Backups,
            "setup" => Self::Setup,
            _ => return None,
        })
    }
}

/// Who gave an order, as the portal says after it checked their session.
#[derive(Clone, Debug, Deserialize)]
pub struct By {
    /// Their portal account id.
    pub account: String,
    pub name: String,
    /// They own this server on the portal.
    #[serde(default)]
    pub owner: bool,
    /// The rights the owner gave them there.
    #[serde(default)]
    pub rights: Vec<String>,
}

/// One order.
#[derive(Clone, Debug, Deserialize)]
pub struct Order {
    /// The portal's number for it, which the answer names.
    pub id: String,
    /// `<part>.<what>`.
    pub kind: String,
    #[serde(default)]
    pub args: Value,
    pub by: By,
}

impl Order {
    /// The text argument `name`.
    pub(crate) fn text(&self, name: &str) -> Result<&str, Refusal> {
        self.args[name]
            .as_str()
            .ok_or_else(|| Refusal::bad(format!("{name} is missing")))
    }

    /// The whole number `name`.
    pub(crate) fn number(&self, name: &str) -> Result<u64, Refusal> {
        self.args[name]
            .as_u64()
            .ok_or_else(|| Refusal::bad(format!("{name} is missing")))
    }
}

/// Why an order was not carried out: a word the portal's page reads, and the words shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: &'static str,
    pub message: String,
}

impl Refusal {
    /// The order itself is wrong.
    pub fn bad(message: impl Into<String>) -> Self {
        Self::of("bad_order", message)
    }

    /// The owner does not allow it on this server.
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::of("not_allowed", message)
    }

    /// This server has no such function now.
    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::of("unavailable", message)
    }

    /// What was asked for is not there.
    pub fn missing(message: impl Into<String>) -> Self {
        Self::of("missing", message)
    }

    /// It was tried and did not work.
    pub fn failed(message: impl Into<String>) -> Self {
        Self::of("failed", message)
    }

    /// The thing changed since it was read.
    pub fn changed(message: impl Into<String>) -> Self {
        Self::of("changed", message)
    }

    fn of(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<anyhow::Error> for Refusal {
    fn from(error: anyhow::Error) -> Self {
        Self::failed(format!("{error:#}"))
    }
}

impl From<std::io::Error> for Refusal {
    fn from(error: std::io::Error) -> Self {
        Self::failed(error.to_string())
    }
}

/// What came of an order.
pub type Outcome = Result<Value, Refusal>;

/// The outcome of order `id` as the portal takes it.
pub(super) fn told(id: &str, outcome: &Outcome) -> Value {
    match outcome {
        Ok(result) => json!({ "id": id, "ok": true, "result": result }),
        Err(why) => json!({
            "id": id,
            "ok": false,
            "error": { "code": why.code, "message": why.message },
        }),
    }
}

/// Whether `order` counts here. The portal checked it already; this is the server's own word:
/// what the owner allows in server.toml.
pub fn check(order: &Order, control: &Control) -> Result<(), Refusal> {
    if !control.enabled {
        return Err(Refusal::forbidden(
            "control from the portal is off on this server",
        ));
    }
    let Some(right) = Right::needed(&order.kind) else {
        return Err(Refusal::unavailable(
            "this server does not know that order; it may need a newer build",
        ));
    };
    if !control.rights.contains(&right) {
        return Err(Refusal::forbidden(format!(
            "server.toml does not allow \"{}\" from the portal (portal_control.rights)",
            right.name()
        )));
    }
    if order.by.owner {
        return Ok(());
    }
    // By username: that is what the owner reads and writes.
    let listed = |name: &String| name.eq_ignore_ascii_case(&order.by.name);
    if !control.accounts.is_empty() && !control.accounts.iter().any(listed) {
        return Err(Refusal::forbidden(
            "server.toml does not list your account (portal_control.accounts)",
        ));
    }
    if !order.by.rights.iter().any(|held| held == right.name()) {
        return Err(Refusal::forbidden(format!(
            "you need the right \"{}\" on this server",
            right.name()
        )));
    }
    Ok(())
}
