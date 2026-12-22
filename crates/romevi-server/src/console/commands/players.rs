// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Commands about who is on the server and who may run admin commands.
use super::super::paint::{DIM, YELLOW, done, fail, heading, paint, say};
use crate::{
    app::Hub,
    config::{Command, Param, Runs, Table, When},
};
use romevi_script::{ParamKind, ace};
use romevi_session::PlayerId;
use std::sync::atomic::Ordering;

/// Where `help` lists these.
const GROUP: &str = "Players";
/// The width of the id column in `players`.
const ID_COLUMN: usize = 3;
/// The width of the name column in `players`: the longest name.
const NAME_COLUMN: usize = crate::config::MAX_PLAYER_NAME;
/// The longest portal account id `admin` takes, in bytes (as the profile store takes it).
const MAX_ACCOUNT: usize = 64;

/// The commands of this group.
pub(super) const TABLE: Table = Table {
    defined_in: file!(),
    commands: &[
        Command {
            name: "players",
            aliases: &["who"],
            group: GROUP,
            help: "Who is on the server",
            params: &[],
            when: When::Console,
            runs: Runs::Here,
        },
        Command {
            name: "kick",
            aliases: &[],
            group: GROUP,
            help: "Remove a player; they can join again",
            params: &[
                Param::new(
                    "player",
                    ParamKind::Player,
                    false,
                    "The player's id (players lists them)",
                ),
                Param::new("reason", ParamKind::Text, true, "Shown to them"),
            ],
            when: When::Console,
            runs: Runs::Resources,
        },
        Command {
            name: "ban",
            aliases: &[],
            group: GROUP,
            help: "Remove a player and keep their account out, for ever or for a while",
            params: &[
                Param::new(
                    "player",
                    ParamKind::Player,
                    false,
                    "The player's id (players lists them)",
                ),
                Param::new(
                    "length",
                    ParamKind::String,
                    true,
                    "How long it lasts: 30m, 12h or 7d (up to 3650d); none for ever",
                ),
                Param::new(
                    "reason",
                    ParamKind::Text,
                    true,
                    "Shown to them and kept with the ban",
                ),
            ],
            when: When::Console,
            runs: Runs::Resources,
        },
        Command {
            name: "unban",
            aliases: &[],
            group: GROUP,
            help: "Let a banned account back in",
            params: &[Param::new(
                "account",
                ParamKind::Number,
                false,
                "The account number the ban printed",
            )],
            when: When::Console,
            runs: Runs::Resources,
        },
        Command {
            name: "flightrecord",
            aliases: &[],
            group: GROUP,
            help: "Ask a player's game (or every game) to write its flight recorder: the last 90 s of where it put the other players and vehicles",
            params: &[Param::new(
                "player",
                ParamKind::Player,
                true,
                "The player's id (players lists them); none for everyone",
            )],
            when: When::Console,
            runs: Runs::Here,
        },
        Command {
            name: "admins",
            aliases: &[],
            group: GROUP,
            help: "Who may run admin commands",
            params: &[],
            when: When::Console,
            runs: Runs::Here,
        },
        Command {
            name: "admin",
            aliases: &[],
            group: GROUP,
            help: "Let a portal account run admin commands, or stop it (until restart)",
            params: &[
                Param::choice("action", &["add", "remove"], false, "add or remove"),
                Param::new("account", ParamKind::String, false, "The portal account id"),
            ],
            when: When::Console,
            runs: Runs::Here,
        },
        Command {
            name: "money",
            aliases: &[],
            group: GROUP,
            help: "A player's cash and bank, or change one, while the server keeps money",
            params: &[
                Param::new(
                    "player",
                    ParamKind::Player,
                    false,
                    "The player's id (players lists them)",
                ),
                Param::choice("account", &["cash", "bank"], true, "cash or bank"),
                Param::choice(
                    "action",
                    &["set", "add", "remove"],
                    true,
                    "set, add or remove",
                ),
                Param::new(
                    "amount",
                    ParamKind::Integer,
                    true,
                    "Whole dollars, 0 to 2147483647",
                ),
            ],
            when: When::Console,
            runs: Runs::Here,
        },
        Command {
            name: "skin_clear",
            aliases: &[],
            group: GROUP,
            help: "Remove the skin this server keeps for a player's account, or every kept skin",
            params: &[Param::new(
                "player",
                ParamKind::String,
                false,
                "A player's id (players lists them), or all",
            )],
            when: When::Console,
            runs: Runs::Here,
        },
    ],
};

pub(super) fn players(shared: &Hub) {
    let lobby = shared.lobby.lock().unwrap_or_else(|e| e.into_inner());
    if lobby.seats.is_empty() {
        say("No one is on the server.");
        return;
    }
    heading(&format!(
        "{} of {} slots",
        lobby.seats.len(),
        shared.capacity.load(Ordering::Acquire)
    ));
    for (id, seat) in &lobby.seats {
        let name = lobby.players.get(id).map_or("?", |p| p.name.as_str());
        let admin = if shared.is_admin(*id, seat) {
            paint(YELLOW, " admin")
        } else {
            String::new()
        };
        let state = if seat.left.is_some() || seat.connection == 0 {
            paint(DIM, " reconnecting")
        } else {
            String::new()
        };
        let account = seat
            .account
            .as_deref()
            .map_or_else(String::new, |a| paint(DIM, &format!("  account {a}")));
        let bucket = match lobby.entities.routing.bucket_of(*id) {
            0 => String::new(),
            b => paint(YELLOW, &format!(" bucket {b}")),
        };
        say(&format!(
            "  {:>ID_COLUMN$}  {name:<NAME_COLUMN$}{admin}{state}{bucket}{account}",
            id.get()
        ));
    }
}

/// `flightrecord [player]`: the order to write the flight recorder, to one game or to all.
pub(super) fn flight_record(shared: &Hub, player: Option<&str>) {
    match player {
        None => {
            shared.ask_flight_record(None);
            done("every game was asked to write its flight recorder (framework.log says where)");
        }
        Some(word) => {
            let Some(id) = word.parse::<u64>().ok().map(PlayerId::new) else {
                fail("a player's id is a number (players lists them)");
                return;
            };
            if !shared.ask_flight_record(Some(id)) {
                fail(&format!("no player {word} is on the server"));
                return;
            }
            done(&format!(
                "player {word}'s game was asked to write its flight recorder (its framework.log says where)"
            ));
        }
    }
}

pub(super) fn admins(shared: &Hub) {
    let permissions = shared.permissions.read().unwrap_or_else(|e| e.into_inner());
    match permissions.owner() {
        Some(owner) => say(&format!(
            "  {owner}  {}",
            paint(DIM, "owner (from the license)")
        )),
        None => say(&paint(DIM, "  The portal did not name an owner.")),
    }
    for (child, _) in permissions
        .links()
        .filter(|(_, parent)| *parent == ace::ADMINS)
    {
        let shown = child.strip_prefix("identifier.account:").unwrap_or(child);
        say(&format!(
            "  {shown}  {}",
            paint(
                DIM,
                "in group.admin (permissions.cfg, the console or a resource)"
            )
        ));
    }
}

pub(super) fn admin(shared: &Hub, action: &str, account: &str) {
    let valid = !account.is_empty()
        && account.len() <= MAX_ACCOUNT
        && account
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !valid {
        fail("an account id is letters, digits, - and _ (as the portal shows it)");
        return;
    }
    let (child, parent) = (
        format!("identifier.account:{account}"),
        ace::ADMINS.to_owned(),
    );
    let adding = action.eq_ignore_ascii_case("add");
    let change = if adding {
        ace::Change::AddPrincipal { child, parent }
    } else {
        ace::Change::RemovePrincipal { child, parent }
    };
    let result = shared
        .permissions
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .apply(&change);
    match result {
        Ok(_) if adding => {
            info!(
                "admin",
                "account {account} may run admin commands (until the server restarts)"
            );
            done(&format!(
                "{account} is an admin until the server restarts; add it to permissions.cfg to keep it"
            ));
        }
        Ok(_) => {
            info!(
                "admin",
                "account {account} may no longer run admin commands"
            );
            done(&format!("{account} is no longer an admin"));
        }
        Err(_) if adding => fail(&format!("{account} is already an admin")),
        Err(_) => fail(&format!("{account} is not a listed admin")),
    }
}
