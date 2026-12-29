// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Console lines and players' commands: start, stop, refresh, a category, a resource's own
//! command, moderation; who may run what.

use super::{Host, NOT_PERMITTED, WorldAction, packets::short};
use crate::app::restart::RESTART_SERVER;
use crate::identity::moderation;
use crate::resources::api::player;
use crate::resources::catalog;
use romevi_script::ace;

/// The most characters of a player's command line the log shows.
const LOGGED_COMMAND: usize = 256;

impl Host {
    /// One console line (also what a resource forwards): moderation, the commands on
    /// resources, `refresh`, or a resource's command run as the console.
    pub fn console(&mut self, line: &str) -> anyhow::Result<()> {
        if let Some(parsed) = moderation::parse(line, 0, &self.connections) {
            let command = parsed.map_err(|why| anyhow::anyhow!("{why}"))?;
            self.moderate(command);
            return Ok(());
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            [
                command @ ("start" | "stop" | "restart" | "ensure"),
                category,
            ] if catalog::is_category(category) => self.category(command, category),
            ["stop", name] => self.stop_one(name),
            ["start", name] => self.start_one(name),
            ["restart", name] => {
                self.stop_one(name)?;
                self.start_one(name)
            }
            ["ensure", name] => {
                if self.running(name) {
                    self.stop_one(name)?;
                }
                self.start_one(name)
            }
            ["refresh"] => self.refresh(),
            _ => {
                self.runtime.command(0, line, true)?;
                info!("command", "console ran {line}");
                Ok(())
            }
        }
    }

    /// `start`, `stop`, `restart` or `ensure` for every resource in a category (`[core]`),
    /// nested categories included, in dependency order.
    pub(super) fn category(&mut self, command: &str, category: &str) -> anyhow::Result<()> {
        let members = self.category_members(category)?;
        let stopping: Vec<String> = match command {
            "start" => Vec::new(),
            _ => members
                .iter()
                .filter(|name| self.running(name))
                .cloned()
                .collect(),
        };
        match command {
            "restart" | "stop" if stopping.is_empty() => {
                anyhow::bail!("nothing in {category} is running; `start {category}` starts it")
            }
            "start" if members.iter().all(|name| self.running(name)) => {
                anyhow::bail!("everything in {category} is already running")
            }
            _ => {}
        }
        let mut failures = self.stop_dependants_first(&stopping);
        let candidates: &[String] = match command {
            "stop" => &[],
            "restart" => &stopping,
            _ => &members,
        };
        let starting: Vec<String> = candidates
            .iter()
            .filter(|name| !self.running(name))
            .cloned()
            .collect();
        if !starting.is_empty() {
            failures.extend(self.start_many(&starting));
            if !self.starts.iter().any(|name| name == category) {
                self.starts.push(category.to_owned());
            }
        }
        if command == "stop" {
            self.starts.retain(|name| name != category);
        }
        category_done(command, category, members.len(), &failures)
    }

    /// The resources in `category`, nested categories included; an error when it is missing or
    /// empty.
    fn category_members(&self, category: &str) -> anyhow::Result<Vec<String>> {
        let index = catalog::Index::scan(&self.root);
        let members = index
            .members(category)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "there is no category folder called {category} in {} (categories are \
                     folders whose name is in brackets, such as resources/[core])",
                    self.root.display()
                )
            })?
            .to_vec();
        if members.is_empty() {
            anyhow::bail!("{category} has no resource folders in it");
        }
        Ok(members)
    }

    /// Stop `stopping`, dependants first: the reverse of the order they started in. What
    /// failed, each as its reason.
    fn stop_dependants_first(&mut self, stopping: &[String]) -> Vec<String> {
        let order: Vec<String> = self
            .bundles
            .iter()
            .rev()
            .map(|bundle| bundle.info.name.clone())
            .filter(|name| stopping.contains(name))
            .collect();
        order
            .iter()
            .filter_map(|name| self.stop_one(name).err())
            .map(|error| format!("{error:#}"))
            .collect()
    }

    /// What the ACEs say about `principals` and `object` (see `ace::Permissions::decision`).
    pub(super) fn decision(&self, principals: &[String], object: &str) -> Option<bool> {
        self.runtime
            .permissions()
            .read()
            .ok()
            .and_then(|permissions| permissions.decision(principals, object))
    }

    /// [`Host::player_command_as`] for a player who did not sign in to the console.
    #[cfg(test)]
    pub(in crate::resources) fn player_command(&mut self, source: u64, command: &str) {
        self.player_command_as(source, command, false);
    }

    /// A command line (`/kick 3`) run by player `source`: `command.<name>` decides, a deny
    /// wins, and a refused player is told. One who is `signed` in to the console may run all.
    pub(super) fn player_command_as(&mut self, source: u64, command: &str, signed: bool) {
        let object = command_object(command);
        let principals = self
            .players
            .get(&source)
            .map(ace::player_principals)
            .unwrap_or_default();
        let decision = self.decision(&principals, &object);
        let authorized = signed || decision == Some(true);
        if object == "command.money" {
            self.money_command(source, command, authorized);
            return;
        }
        if let Some(parsed) = moderation::parse(command, source, &self.connections) {
            if !authorized {
                self.reply(source, NOT_PERMITTED);
                return;
            }
            match parsed {
                Ok(moderation) => self.moderate(moderation),
                Err(why) => self.reply(source, why),
            }
            return;
        }
        let who = self
            .players
            .get(&source)
            .map_or_else(|| format!("player {source}"), |player| player.name.clone());
        let shown = logged(command);
        if !signed && decision == Some(false) {
            debug!(
                "command",
                "{who} · #{source} ran {shown}: an ACE denies {object}"
            );
            self.reply(source, NOT_PERMITTED);
            return;
        }
        match self.runtime.command(source, command, authorized) {
            Ok(()) => info!("command", "{who} · #{source} ran {shown}"),
            Err(error) => match romevi_script::refusal(&error) {
                Some(usage) => {
                    let usage = usage.to_owned();
                    debug!(
                        "command",
                        "{who} · #{source} ran {shown}: {}",
                        logged(&usage)
                    );
                    self.reply(source, &usage);
                }
                None => {
                    debug!(
                        "command",
                        "{who} · #{source} ran {shown}: refused ({})",
                        logged(&error.to_string())
                    );
                    self.reply(source, NOT_PERMITTED);
                }
            },
        }
    }

    /// `/money ...` as player `source` ran it: the console's `money`, for a player allowed
    /// `command.money`.
    pub(super) fn money_command(&mut self, source: u64, command: &str, authorized: bool) {
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        let (Some(shared), true) = (shared, authorized) else {
            self.reply(source, NOT_PERMITTED);
            return;
        };
        let by = self.players.get(&source).map_or_else(
            || format!("player {source}"),
            |p| format!("{} · #{source}", p.name),
        );
        let args: Vec<&str> = command.split_whitespace().skip(1).collect();
        info!("command", "{by} ran {}", logged(command));
        let answer = crate::app::money::command(&shared, &args, &by).unwrap_or_else(|why| why);
        self.reply(source, &answer);
    }

    pub(super) fn resource_command(&mut self, resource: &str, line: &str) {
        let typed = line
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_start_matches('/')
            .to_ascii_lowercase();
        let builtin = crate::console::builtin(&typed);
        let object = format!(
            "command.{}",
            builtin.map_or(typed.as_str(), |found| found.name)
        );
        let hub = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        let shown = hub.map_or_else(
            || line.to_owned(),
            |shared| crate::console::unveiled(&shared, line),
        );
        let asked = Asked {
            resource,
            line,
            shown,
            decision: self.decision(&[ace::resource_principal(resource)], &object),
            object,
        };
        if let Some(change) = ace::Change::parse(line) {
            return self.resource_ace(&asked, change);
        }
        let registered = self
            .runtime
            .commands()
            .into_iter()
            .find(|command| command.name == typed);
        let restricted = match (&builtin, &registered) {
            (Some(_), _) => true,
            (None, Some(command)) => command.restricted,
            (None, None) => return asked.refuse(&format!("there is no command {typed}")),
        };
        let allowed = if restricted {
            asked.decision == Some(true)
        } else {
            asked.decision != Some(false)
        };
        if !allowed {
            return asked.refuse(&asked.not_allowed());
        }
        self.run_for_resource(&asked, builtin);
    }

    /// An ACE change a resource ran (`add_ace` and the rest): only when it is allowed to.
    fn resource_ace(&mut self, asked: &Asked<'_>, change: Result<ace::Change, String>) {
        if asked.decision != Some(true) {
            return asked.refuse(&asked.not_allowed());
        }
        let change = match change {
            Ok(change) => change,
            Err(why) => return asked.refuse(&why),
        };
        let applied = self
            .runtime
            .permissions()
            .write()
            .map_err(|_| "the permissions are unavailable".to_owned())
            .and_then(|mut permissions| permissions.apply(&change));
        match applied {
            Ok(what) => info!("admin", "{}: {what}", asked.resource),
            Err(why) => debug!("admin", "{} ran {}: {why}", asked.resource, asked.shown),
        }
    }

    /// Run a command a resource may run: the server's own (here, or by the console) or a
    /// resource's.
    fn run_for_resource(
        &mut self,
        asked: &Asked<'_>,
        builtin: Option<&'static crate::console::Builtin>,
    ) {
        let (resource, line, shown) = (asked.resource, asked.line, &asked.shown);
        let rest = line
            .split_once(char::is_whitespace)
            .map_or("", |(_, rest)| rest.trim());
        match builtin {
            Some(command) if command.name == "quit" => {
                asked.refuse("resources cannot close the server");
            }
            Some(command) if command.name == RESTART_SERVER => {
                if !self.allowed_by_name(resource, &asked.object) {
                    return asked.refuse(&asked.not_allowed());
                }
                info!("command", "{resource} ran {shown}");
                self.actions
                    .push(WorldAction::RestartServer(resource.to_owned()));
            }
            Some(command) if command.forward => {
                if let Err(error) = self.console(&format!("{} {rest}", command.name)) {
                    asked.refuse(&format!("{error:#}"));
                } else {
                    info!("command", "{resource} ran {shown}");
                }
            }
            Some(_) => match self.world.as_ref().and_then(std::sync::Weak::upgrade) {
                Some(shared) => {
                    info!("command", "{resource} ran {shown}");
                    crate::console::execute(&shared, line);
                }
                None => asked.refuse("the server's own commands are not available here"),
            },
            None => match self.runtime.command(0, line, true) {
                Ok(()) => info!("command", "{resource} ran {shown}"),
                Err(error) => asked.refuse(&romevi_script::describe_failure(resource, &error)),
            },
        }
    }

    /// Whether the owner allows `resource` the very `object`, and not only all of `command`.
    fn allowed_by_name(&self, resource: &str, object: &str) -> bool {
        let principals = [ace::resource_principal(resource)];
        let permissions = self.runtime.permissions();
        permissions
            .read()
            .is_ok_and(|known| known.granted(&principals, object))
    }

    /// A kick, a ban or an unban to carry out; a player removed leaves as `'kicked'`.
    pub(super) fn moderate(&mut self, command: moderation::Command) {
        if let moderation::Action::Remove { target, .. } = &command.action {
            player::kicked(&self.book, *target);
        }
        self.actions.push(WorldAction::Moderate(command));
    }
}

/// What a player typed as the log shows it: one line of plain text.
pub(super) fn logged(command: &str) -> String {
    short(Some(command), LOGGED_COMMAND)
}

/// `command.<name>`: the ACE object that guards a command line such as `/kick 3`.
pub(super) fn command_object(line: &str) -> String {
    let name = line
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_start_matches('/')
        .to_ascii_lowercase();
    format!("command.{name}")
}

/// The log line of a category's command done, or the error of what failed in it.
fn category_done(
    command: &str,
    category: &str,
    members: usize,
    failures: &[String],
) -> anyhow::Result<()> {
    if failures.is_empty() {
        info!(
            "resource",
            "{category}: {members} resource{} {}",
            if members == 1 { "" } else { "s" },
            if command == "stop" {
                "stopped"
            } else {
                "running"
            }
        );
        return Ok(());
    }
    for failure in failures {
        error!("resource", "{failure}");
    }
    anyhow::bail!(
        "{category}: {} of {members} did not {command}; the reasons are above",
        failures.len(),
    )
}

/// A command a resource ran with `Command.Run`, and what its ACEs decide about it.
struct Asked<'a> {
    resource: &'a str,
    line: &'a str,
    /// The line as the log may have it, without the value it gives a secret.
    shown: String,
    /// `command.<name>`.
    object: String,
    decision: Option<bool>,
}

impl Asked<'_> {
    /// Log that the command was refused, and why.
    fn refuse(&self, why: &str) {
        warn!(
            "command",
            "{} ran Command.Run(\"{}\"), refused: {why}", self.resource, self.shown
        );
    }

    /// Why the ACEs do not let the resource run it.
    fn not_allowed(&self) -> String {
        let (resource, object) = (self.resource, &self.object);
        if self.decision == Some(false) {
            format!("an ACE denies resource.{resource} {object}")
        } else {
            format!(
                "it is not allowed {object}; {}",
                crate::config::to_keep(&romevi_script::ace::Change::AddAce(
                    romevi_script::ace::Ace {
                        principal: format!("resource.{resource}"),
                        object: object.clone(),
                        allow: true,
                    }
                ))
            )
        }
    }
}
