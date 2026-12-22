// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Reading the lines of server.cfg and the files it runs: each line's directive, and the limits
//! on nesting and size.
use super::{EventZone, MAX_EVENT_ZONES, Registry, Settings, retired, values, words};
use anyhow::{Context, bail};
use romevi_session::resource;
use std::{
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
};

/// Files open at once: server.cfg and seven nested `exec`s.
pub(crate) const MAX_DEPTH: usize = 8;
/// The largest file read, in bytes.
pub(crate) const MAX_FILE: u64 = 64 * 1024;
/// The most `add_blocked_name` words.
const MAX_BLOCKED_NAMES: usize = 4096;

impl Settings {
    /// One line, cut into words: `args[0]` is the directive, one of the server.cfg commands of
    /// `registry` (or a retired one).
    pub(super) fn directive(
        &mut self,
        registry: &Registry,
        root: &Path,
        args: &[String],
        stack: &mut Vec<PathBuf>,
    ) -> anyhow::Result<()> {
        let Some(name) = args.first() else {
            return Ok(());
        };
        if let Some(retired) = retired::command(name) {
            return retired.apply();
        }
        if let Some(command) = registry.server_cfg_command(name) {
            return self.command(registry, root, command.name, args, stack);
        }
        // A setting written without `set` (`sv_upnp on`) is read as `set sv_upnp on`; a retired
        // one is skipped as it is after `set`.
        let known = registry.setting(name).is_some() || retired::setting(name).is_some();
        match (known, &args[1..]) {
            (true, [value]) => self.setting(registry, name, value),
            (true, _) => bail!("{name} takes one value: `set {name} <value>`"),
            (false, _) => bail!("unsupported directive; see server.cfg.example"),
        }
    }

    /// Runs server.cfg command `name`; `args` is the whole line.
    fn command(
        &mut self,
        registry: &Registry,
        root: &Path,
        name: &str,
        args: &[String],
        stack: &mut Vec<PathBuf>,
    ) -> anyhow::Result<()> {
        let rest = &args[1..];
        match name {
            "exec" => {
                let [file] = rest else {
                    bail!("exec requires one relative file");
                };
                self.file(registry, root, &root.join(file), stack)?;
            }
            "ensure" | "start" => {
                let [resource] = rest else {
                    bail!("{name} takes one resource name (its folder's name) or a [category]");
                };
                self.start(resource)?;
            }
            "add_ace" | "remove_ace" | "add_principal" | "remove_principal" => {
                self.permission(&args.join(" "))?
            }
            "add_world_event_free_zone" => self.add_event_zone(rest)?,
            "remove_world_event_free_zone" => self.remove_event_zone(rest)?,
            "endpoint_add_udp" => self.udp = Some(endpoint(name, rest, self.udp)?),
            "endpoint_add_tcp" => self.tcp = Some(endpoint(name, rest, self.tcp)?),
            "sv_hostname" => {
                let [hostname] = rest else {
                    bail!("sv_hostname requires one quoted name");
                };
                if hostname.is_empty() || !values::valid_hostname(hostname) {
                    bail!("invalid server name");
                }
                self.hostname = Some(hostname.clone());
            }
            "sv_maxclients" => {
                let [count] = rest else {
                    bail!("sv_maxclients requires a number");
                };
                let count = count.parse::<usize>().context("invalid capacity")?;
                let ceiling = romevi_session::PLAYER_CEILING;
                if !(values::MIN_SLOTS..=ceiling).contains(&count) {
                    bail!("sv_maxclients must be {} to {ceiling}", values::MIN_SLOTS);
                }
                self.capacity = Some(count);
            }
            "set" => {
                let [key, value] = rest else {
                    bail!("set requires a key and one quoted value");
                };
                self.setting(registry, key, value)?;
            }
            "occluder" | "occluder_remove" => self.occluder(name, rest)?,
            "add_blocked_name" => {
                let [word] = rest else {
                    bail!("add_blocked_name takes one word");
                };
                self.block_name(word)?;
            }
            _ => bail!("{name} is not read from server.cfg"),
        }
        Ok(())
    }

    /// Reads one file and runs its lines. `stack` holds the files being read (server.cfg
    /// first), so a file cannot run itself or one that runs it.
    pub(super) fn file(
        &mut self,
        registry: &Registry,
        root: &Path,
        path: &Path,
        stack: &mut Vec<PathBuf>,
    ) -> anyhow::Result<()> {
        let path = path.canonicalize().context("included config file")?;
        if !path.starts_with(root) || stack.contains(&path) || stack.len() >= MAX_DEPTH {
            bail!("config include escapes its directory, cycles or exceeds depth 8");
        }
        if fs::metadata(&path)?.len() > MAX_FILE {
            bail!("config file exceeds 64 KiB");
        }
        let text = fs::read_to_string(&path)?;
        // It may have grown since it was measured.
        if text.len() as u64 > MAX_FILE {
            bail!("config file exceeds 64 KiB");
        }
        // Errors name the file as the owner knows it: its place in server.cfg's folder.
        let shown = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();
        stack.push(path);
        let result = self.lines(registry, root, &shown, &text, stack);
        stack.pop();
        result
    }

    fn lines(
        &mut self,
        registry: &Registry,
        root: &Path,
        shown: &str,
        text: &str,
        stack: &mut Vec<PathBuf>,
    ) -> anyhow::Result<()> {
        for (index, line) in text.lines().enumerate() {
            let number = index + 1;
            let args = words(line).with_context(|| format!("{shown}:{number}"))?;
            let Some(first) = args.first() else {
                continue;
            };
            let first = first.clone();
            self.directive(registry, root, &args, stack)
                .with_context(|| format!("{shown}:{number} directive {first}"))?;
        }
        Ok(())
    }

    /// `ensure`/`start`: the first mention of a name keeps its place; later ones do nothing.
    fn start(&mut self, name: &str) -> anyhow::Result<()> {
        if !values::is_category(name) {
            resource::check_name(name)?;
        }
        if self.starts.iter().any(|started| started == name) {
            return Ok(());
        }
        self.starts.push(name.to_owned());
        Ok(())
    }

    /// A permission line. A change that changes nothing (a grant made twice, removing what is
    /// not there) is a note, not a reason to stop.
    fn permission(&mut self, line: &str) -> anyhow::Result<()> {
        let change = match romevi_script::ace::Change::parse(line) {
            None => bail!("not a permission command"),
            Some(Err(why)) => bail!(why),
            Some(Ok(change)) => change,
        };
        if let Err(why) = self.permissions.apply(&change) {
            warn!("setting", "server.cfg: {line}: {why}");
        }
        Ok(())
    }

    /// `add_world_event_free_zone`: a zone, in the place of an earlier one of its name.
    fn add_event_zone(&mut self, words: &[String]) -> anyhow::Result<()> {
        let zone = EventZone::parse(words).map_err(anyhow::Error::msg)?;
        self.event_zones.retain(|known| known.name != zone.name);
        if self.event_zones.len() >= MAX_EVENT_ZONES {
            bail!("at most {MAX_EVENT_ZONES} world event free zones");
        }
        self.event_zones.push(zone);
        Ok(())
    }

    /// `remove_world_event_free_zone`: the zone of that name, when an earlier line added it.
    fn remove_event_zone(&mut self, words: &[String]) -> anyhow::Result<()> {
        let [zone] = words else {
            bail!("remove_world_event_free_zone takes one name");
        };
        self.event_zones.retain(|known| known.name != *zone);
        Ok(())
    }

    /// `add_blocked_name`: one word, trimmed.
    /// An `occluder` line (a box by name; the same name replaces it) or an `occluder_remove`.
    fn occluder(&mut self, name: &str, rest: &[String]) -> anyhow::Result<()> {
        if name == "occluder_remove" {
            let [name] = rest else {
                bail!("occluder_remove takes the box's name");
            };
            self.occluders.retain(|known| &known.name != name);
            return Ok(());
        }
        let words: Vec<&str> = rest.iter().map(String::as_str).collect();
        let line = super::occluder::parse(&words).map_err(anyhow::Error::msg)?;
        self.occluders.retain(|known| known.name != line.name);
        self.occluders.push(line);
        Ok(())
    }

    fn block_name(&mut self, word: &str) -> anyhow::Result<()> {
        let word = word.trim();
        let max = values::MAX_PLAYER_NAME;
        if word.is_empty()
            || word.chars().count() > max
            || word.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            bail!("add_blocked_name takes one word of up to {max} characters");
        }
        if self.blocked_names.len() >= MAX_BLOCKED_NAMES {
            bail!("at most {MAX_BLOCKED_NAMES} blocked names");
        }
        self.blocked_names.push(word.to_owned());
        Ok(())
    }
}

/// An `endpoint_add_udp`/`endpoint_add_tcp` line: one address, given once.
fn endpoint(
    name: &str,
    rest: &[String],
    earlier: Option<SocketAddr>,
) -> anyhow::Result<SocketAddr> {
    let [address] = rest else {
        bail!("{name} takes one \"ip:port\"");
    };
    if earlier.is_some() {
        bail!("one {name} line at most (the server listens on one address)");
    }
    address.parse().context("invalid endpoint address")
}
