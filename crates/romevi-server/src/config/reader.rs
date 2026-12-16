// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Reading the lines of server.cfg and the files it runs: each line's directive, and the limits
//! on nesting and size.
use super::{Settings, retired::moved_to_portal, words};
use anyhow::{Context, bail};
use romevi_session::resource;
use std::{
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
};

/// Files open at once: server.cfg and seven nested `exec`s.
const MAX_DEPTH: usize = 8;
/// The largest file read, in bytes.
const MAX_FILE: u64 = 64 * 1024;
/// The most `add_blocked_name` words.
const MAX_BLOCKED_NAMES: usize = 4096;
/// The longest server name, in characters.
const MAX_HOSTNAME: usize = 64;

impl Settings {
    /// One line, cut into words: `args[0]` is the directive.
    pub(super) fn directive(
        &mut self,
        root: &Path,
        args: &[String],
        stack: &mut Vec<PathBuf>,
    ) -> anyhow::Result<()> {
        let Some((name, rest)) = args.split_first() else {
            return Ok(());
        };
        match name.as_str() {
            "exec" => {
                let [file] = rest else {
                    bail!("exec requires one relative file");
                };
                self.file(root, &root.join(file), stack)?;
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
            "endpoint_add_udp" => self.udp = Some(endpoint(name, rest, self.udp)?),
            "endpoint_add_tcp" => self.tcp = Some(endpoint(name, rest, self.tcp)?),
            "sv_hostname" => {
                let [hostname] = rest else {
                    bail!("sv_hostname requires one quoted name");
                };
                if hostname.is_empty()
                    || hostname.chars().count() > MAX_HOSTNAME
                    || hostname.chars().any(char::is_control)
                {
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
                if !(2..=ceiling).contains(&count) {
                    bail!("sv_maxclients must be 2 to {ceiling}");
                }
                self.capacity = Some(count);
            }
            "set" => {
                let [key, value] = rest else {
                    bail!("set requires a key and one quoted value");
                };
                self.setting(key, value)?;
            }
            "sets" => moved_to_portal("sets"),
            "add_blocked_name" => {
                let [word] = rest else {
                    bail!("add_blocked_name takes one word");
                };
                self.block_name(word)?;
            }
            _ => bail!("unsupported directive; see server.cfg.example"),
        }
        Ok(())
    }

    /// Reads one file and runs its lines. `stack` holds the files being read (server.cfg
    /// first), so a file cannot run itself or one that runs it.
    pub(super) fn file(
        &mut self,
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
        let result = self.lines(root, &shown, &text, stack);
        stack.pop();
        result
    }

    fn lines(
        &mut self,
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
            self.directive(root, &args, stack)
                .with_context(|| format!("{shown}:{number} directive {first}"))?;
        }
        Ok(())
    }

    /// `ensure`/`start`: the first mention of a name keeps its place; later ones do nothing.
    fn start(&mut self, name: &str) -> anyhow::Result<()> {
        if !crate::resources::is_category(name) {
            resource::check_name(name)?;
        }
        if self.starts.iter().any(|started| started == name) {
            return Ok(());
        }
        if self.starts.len() >= resource::MAX_RESOURCES {
            bail!("resource limit exceeded");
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

    /// `add_blocked_name`: one word, trimmed.
    fn block_name(&mut self, word: &str) -> anyhow::Result<()> {
        let word = word.trim();
        let max = crate::names::MAX_LEN;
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
