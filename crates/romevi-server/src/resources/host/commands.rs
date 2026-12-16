// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Console lines and players' commands: start, stop, refresh, a category, a resource's own
//! command, moderation; who may run what.

use super::{Host, NOT_PERMITTED, WorldAction};
use crate::identity::moderation;
use crate::resources::api::player;
use crate::resources::catalog;
use romevi_script::ace;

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
        let index = catalog::Index::scan(&self.root);
        let members: Vec<String> = index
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
        let mut failures = Vec::new();
        let stopping: Vec<String> = match command {
            "start" => Vec::new(),
            _ => members
                .iter()
                .filter(|n| self.running(n))
                .cloned()
                .collect(),
        };
        match command {
            "restart" | "stop" if stopping.is_empty() => {
                anyhow::bail!("nothing in {category} is running; `start {category}` starts it")
            }
            "start" if members.iter().all(|n| self.running(n)) => {
                anyhow::bail!("everything in {category} is already running")
            }
            _ => {}
        }
        // Dependants first: the reverse of the order they started in.
        let order: Vec<String> = self
            .bundles
            .iter()
            .rev()
            .map(|b| b.info.name.clone())
            .filter(|name| stopping.contains(name))
            .collect();
        for name in &order {
            if let Err(error) = self.stop_one(name) {
                failures.push(format!("{error:#}"));
            }
        }
        let starting: Vec<String> = match command {
            "stop" => Vec::new(),
            "restart" => stopping
                .iter()
                .filter(|n| !self.running(n))
                .cloned()
                .collect(),
            _ => members
                .iter()
                .filter(|n| !self.running(n))
                .cloned()
                .collect(),
        };
        if !starting.is_empty() {
            failures.extend(self.start_many(&starting));
            if !self.starts.iter().any(|n| n == category) {
                self.starts.push(category.to_owned());
            }
        }
        if command == "stop" {
            self.starts.retain(|n| n != category);
        }
        if failures.is_empty() {
            info!(
                "resource",
                "{category}: {} resource{} {}",
                members.len(),
                if members.len() == 1 { "" } else { "s" },
                if command == "stop" {
                    "stopped"
                } else {
                    "running"
                }
            );
            return Ok(());
        }
        for failure in &failures {
            error!("resource", "{failure}");
        }
        anyhow::bail!(
            "{category}: {} of {} did not {command}; the reasons are above",
            failures.len(),
            members.len()
        )
    }

    /// What the ACEs say about `principals` and `object` (see `ace::Permissions::decision`).
    pub(super) fn decision(&self, principals: &[String], object: &str) -> Option<bool> {
        self.runtime
            .permissions()
            .read()
            .ok()
            .and_then(|permissions| permissions.decision(principals, object))
    }

    /// A command line (`/kick 3`) run by player `source`: `command.<name>` decides, a deny
    /// wins, and a refused player is told.
    pub(in crate::resources) fn player_command(&mut self, source: u64, command: &str) {
        let object = command_object(command);
        let principals = self
            .players
            .get(&source)
            .map(ace::player_principals)
            .unwrap_or_default();
        let decision = self.decision(&principals, &object);
        let authorized = decision == Some(true);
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
        if decision == Some(false) {
            debug!(
                "command",
                "{who} · #{source} ran {command}: an ACE denies {object}"
            );
            self.reply(source, NOT_PERMITTED);
            return;
        }
        match self.runtime.command(source, command, authorized) {
            Ok(()) => info!("command", "{who} · #{source} ran {command}"),
            Err(error) => match romevi_script::refusal(&error) {
                Some(usage) => {
                    let usage = usage.to_owned();
                    debug!("command", "{who} · #{source} ran {command}: {usage}");
                    self.reply(source, &usage);
                }
                None => {
                    debug!(
                        "command",
                        "{who} · #{source} ran {command}: refused ({error})"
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
        info!("command", "{by} ran {command}");
        let answer = crate::app::money::command(&shared, &args, &by).unwrap_or_else(|why| why);
        self.reply(source, &answer);
    }

    pub(super) fn resource_command(&mut self, resource: &str, line: &str) {
        let principals = [ace::resource_principal(resource)];
        let typed = line
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_start_matches('/')
            .to_ascii_lowercase();
        let builtin = crate::console::builtin(&typed);
        let name = builtin.map_or(typed.as_str(), |b| b.name);
        let object = format!("command.{name}");
        let decision = self.decision(&principals, &object);
        let refuse = |why: &str| {
            warn!(
                "command",
                "{resource} ran Command.Run(\"{line}\"), refused: {why}"
            );
        };
        let not_allowed = || {
            if decision == Some(false) {
                format!("an ACE denies resource.{resource} {object}")
            } else {
                format!(
                    "it is not allowed {object}; server.cfg needs `add_ace resource.{resource} \
                     {object} allow`"
                )
            }
        };
        if let Some(change) = ace::Change::parse(line) {
            if decision != Some(true) {
                return refuse(&not_allowed());
            }
            let change = match change {
                Ok(change) => change,
                Err(why) => return refuse(&why),
            };
            let applied = self
                .runtime
                .permissions()
                .write()
                .map_err(|_| "the permissions are unavailable".to_owned())
                .and_then(|mut permissions| permissions.apply(&change));
            match applied {
                Ok(what) => info!("admin", "{resource}: {what}"),
                Err(why) => debug!("admin", "{resource} ran {line}: {why}"),
            }
            return;
        }
        let registered = self
            .runtime
            .commands()
            .into_iter()
            .find(|c| c.name == typed);
        let restricted = match (&builtin, &registered) {
            (Some(_), _) => true,
            (None, Some(command)) => command.restricted,
            (None, None) => return refuse(&format!("there is no command {typed}")),
        };
        let allowed = if restricted {
            decision == Some(true)
        } else {
            decision != Some(false)
        };
        if !allowed {
            return refuse(&not_allowed());
        }
        let rest = line
            .split_once(char::is_whitespace)
            .map_or("", |(_, rest)| rest.trim());
        match builtin {
            Some(b) if b.name == "quit" => refuse("resources cannot close the server"),
            Some(b) if b.forward => {
                if let Err(error) = self.console(&format!("{} {rest}", b.name)) {
                    refuse(&format!("{error:#}"));
                } else {
                    info!("command", "{resource} ran {line}");
                }
            }
            Some(_) => match self.world.as_ref().and_then(std::sync::Weak::upgrade) {
                Some(shared) => {
                    info!("command", "{resource} ran {line}");
                    crate::console::execute(&shared, line);
                }
                None => refuse("the server's own commands are not available here"),
            },
            None => match self.runtime.command(0, line, true) {
                Ok(()) => info!("command", "{resource} ran {line}"),
                Err(error) => refuse(&romevi_script::describe_failure(resource, &error)),
            },
        }
    }

    /// A kick, a ban or an unban to carry out; a player removed leaves as `'kicked'`.
    pub(super) fn moderate(&mut self, command: moderation::Command) {
        if let moderation::Action::Remove { target, .. } = &command.action {
            player::kicked(&self.book, *target);
        }
        self.actions.push(WorldAction::Moderate(command));
    }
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
