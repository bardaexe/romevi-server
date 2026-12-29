// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players who use the server's console from the chat: with a permission for a command
//! (`command.<name>`), or signed in with the RCON password (`/rcon`). What it says goes to them
//! alone, as every command's answer does (`Command.OnReply`). An admin's `command` is not enough
//! for what changes the server: `console::OPEN_TO_ADMINS`.
//!
//! The line comes from a resource (`player:RunCommand`, a chat's). It acts with the player's
//! rights there, so only one the owner trusts with that may pass on the server's own commands:
//! `console.chat` allowed for `resource.<name>`. Any other would have what every player who
//! writes in its page may do.
use super::{Host, NOT_PERMITTED};
use crate::{
    app::Hub,
    console::{
        OPEN_TO_ADMINS,
        operate::{self, Answer, Operator, Way},
    },
    identity::moderation::PLAYER_COMMANDS,
    resources::thread::run_console,
};
use romevi_script::ace::{self, Ace, Change};
use std::{sync::Arc, time::Instant};

/// The command that signs a player in, and its word to sign out.
const SIGN_IN: &str = "rcon";
const SIGN_OUT: &str = "out";
/// What a resource must be allowed to pass on the server's own commands.
const RELAY: &str = "console.chat";
/// The most lines of an answer a player is sent.
const MOST_REPLIES: usize = 100;

impl Host {
    /// A line a player gave `resource`, run as that player.
    pub(super) fn typed_in_page(&mut self, resource: &str, player: u64, line: &str) {
        if !self.players.contains_key(&player) {
            return;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some((name, rest)) = words.split_first() else {
            return;
        };
        if name.eq_ignore_ascii_case(SIGN_IN) {
            let answer = self.sign_in_command(resource, player, rest);
            return self.reply(player, &answer);
        }
        // Signed in with the password, a player may do what the console may.
        let signed = self.signed_in(player) && self.relays_console(resource);
        let line = format!("/{line}");
        if !self.console_command(resource, (player, signed), &line) {
            self.player_command_as(player, &line, signed);
        }
    }

    /// `/rcon`: the server's own code asks for the password in the player's game; what it tells
    /// them meanwhile.
    fn sign_in_command(&mut self, resource: &str, player: u64, rest: &[&str]) -> String {
        let Some(shared) = self.hub() else {
            return NOT_PERMITTED.to_owned();
        };
        match rest {
            [] => {}
            [word] if word.eq_ignore_ascii_case(SIGN_OUT) => {
                return if shared.operators.sign_out(player) {
                    "You are signed out of the server's console."
                } else {
                    "You are not signed in."
                }
                .to_owned();
            }
            _ => {
                return "Write /rcon alone and type the password into the field that opens. If you just wrote it here, change it: the chat has seen it.".to_owned();
            }
        }
        if self.signed_in(player) {
            return "You are signed in to the server's console. /rcon out ends it.".to_owned();
        }
        if !self.relays_console(resource) {
            return not_a_relay(resource);
        }
        let connection = self.connections.get(&player).copied().unwrap_or_default();
        match shared.console_ask(player, connection) {
            Ok(()) => "Type the server's RCON password into the field.".to_owned(),
            Err(why) => why,
        }
    }

    /// Runs `line` when it is one of the server's own commands. False when it is not, or when it
    /// is one that players have always had (kicks, bans, money) or a resource's of that name.
    fn console_command(
        &mut self,
        resource: &str,
        (player, signed): (u64, bool),
        line: &str,
    ) -> bool {
        let Some(name) = operate::own_command(line) else {
            return false;
        };
        let typed = super::commands::command_object(line);
        let taken = |known: &romevi_script::CommandInfo| typed == format!("command.{}", known.name);
        if name == "money"
            || PLAYER_COMMANDS.contains(&name)
            || self.runtime.commands().iter().any(taken)
        {
            return false;
        }
        if let Some(why) = (!signed).then(|| self.not_allowed(player, name)).flatten() {
            self.reply(player, &why);
            return true;
        }
        if !self.relays_console(resource) {
            self.reply(player, &not_a_relay(resource));
            return true;
        }
        let Some(shared) = self.hub() else {
            self.reply(player, "The server's own commands are not available here.");
            return true;
        };
        let who = self.players.get(&player).map(|known| known.name.clone());
        let who = format!("{} · #{player}", who.unwrap_or_default());
        let by = Operator::new(&who, Way::Game);
        let answer = operate::here(&shared, &by, line, |line| {
            let ok = run_console(self, line);
            // What failed in the scripts it started belongs to the answer.
            self.log_errors();
            ok
        });
        self.answer(player, &answer);
        if answer.closes {
            operate::close(&shared);
        }
        true
    }

    /// Why `player` may not run the server's own command `name`, if they may not: `command` alone,
    /// which every admin has, is enough for [`OPEN_TO_ADMINS`] only.
    fn not_allowed(&self, player: u64, name: &str) -> Option<String> {
        let principals = self.players.get(&player).map(ace::player_principals);
        let principals = principals.unwrap_or_default();
        let object = format!("command.{name}");
        if self.decision(&principals, &object) != Some(true) {
            return Some(NOT_PERMITTED.to_owned());
        }
        let granted = || {
            let permissions = self.runtime.permissions();
            let permissions = permissions.read().ok();
            permissions.is_some_and(|known| known.granted(&principals, &object))
        };
        if OPEN_TO_ADMINS.contains(&name) || granted() {
            return None;
        }
        Some(format!(
            "/{name} needs a permission of its own, {object}, or the RCON password."
        ))
    }

    /// Sends `answer` to `player` alone, line by line.
    fn answer(&mut self, player: u64, answer: &Answer) {
        let lines: Vec<&String> = answer
            .lines
            .iter()
            .filter(|line| !line.trim().is_empty())
            .collect();
        if lines.is_empty() {
            let said = if answer.ok { "Done." } else { "It failed." };
            return self.reply(player, said);
        }
        for line in lines.iter().take(MOST_REPLIES) {
            self.reply(player, line);
        }
        if let Some(more) = lines.len().checked_sub(MOST_REPLIES).filter(|n| *n > 0) {
            self.reply(
                player,
                &format!("{more} more lines; the console has them all."),
            );
        }
    }

    /// `player` signed in with the RCON password on the connection they have now.
    fn signed_in(&self, player: u64) -> bool {
        let connection = self.connections.get(&player).copied();
        self.hub()
            .zip(connection)
            .is_some_and(|(shared, connection)| {
                shared.operators.signed(player, connection, Instant::now())
            })
    }

    /// The owner lets `resource` pass on the server's own commands from players.
    fn relays_console(&self, resource: &str) -> bool {
        self.decision(&[ace::resource_principal(resource)], RELAY) == Some(true)
    }

    /// `player` left: they are the console no more.
    pub(super) fn signed_out(&self, player: u64) {
        if let Some(shared) = self.hub() {
            shared.operators.left(player);
        }
    }

    fn hub(&self) -> Option<Arc<Hub>> {
        self.world.as_ref().and_then(std::sync::Weak::upgrade)
    }
}

/// What a player is told whose chat may not pass on the server's commands; the log says how the
/// owner lets it.
fn not_a_relay(resource: &str) -> String {
    let how = crate::config::to_keep(&Change::AddAce(Ace {
        principal: ace::resource_principal(resource),
        object: RELAY.to_owned(),
        allow: true,
    }));
    warn!(
        "command",
        "{resource} may not pass on the server's own commands from players; to let it, {how}"
    );
    format!("{resource} may not pass on the server's own commands. The console says how to let it.")
}
