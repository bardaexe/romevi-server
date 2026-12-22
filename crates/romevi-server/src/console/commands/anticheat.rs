// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `anticheat`: how the anti-cheat stands, who has a flag, clearing one, and exempting a player.
//! A flag shows its category and its state; what led to it is not shown.
use super::super::paint::{done, fail, say};
use crate::{
    app::Hub,
    config::{Command, Param, Runs, Table, When},
    guard::flags::{Who, category_named, category_word},
    guard::holds::What,
};
use romevi_guard_api::signal::Category;
use romevi_script::ParamKind;
use std::time::Duration;

/// Where `help` lists it.
const GROUP: &str = "Anti-cheat";
/// What names an account in place of a player who is here.
const ACCOUNT: &str = "account:";
const USAGE: &str = "usage: anticheat, anticheat flags [player], anticheat clear <player> [category], or anticheat exempt <player> <what> [seconds]";

/// The commands of this group.
pub(super) const TABLE: Table = Table {
    defined_in: file!(),
    commands: &[Command {
        name: "anticheat",
        aliases: &[],
        group: GROUP,
        help: "How the anti-cheat stands; `anticheat flags [player]`, `anticheat clear <player> [category]`, `anticheat exempt <player> <what> [seconds]`",
        params: &[
            Param::choice(
                "action",
                &["flags", "clear", "exempt"],
                true,
                "What to do; how it stands when left out",
            ),
            Param::new(
                "player",
                ParamKind::String,
                true,
                "A player's id, or account:<number> for one who is not here",
            ),
            Param::new(
                "what",
                ParamKind::String,
                true,
                "clear: a category; exempt: movement, flight, speed, teleport, health, weapons, combat or all",
            ),
            Param::new(
                "seconds",
                ParamKind::Integer,
                true,
                "exempt: how long; until they leave when left out",
            ),
        ],
        when: When::Console,
        runs: Runs::Here,
    }],
};

/// `anticheat ...`.
pub(super) fn anticheat(shared: &Hub, args: &[&str]) {
    let answer = match args {
        [] => {
            standing(shared).iter().for_each(|line| say(line));
            return;
        }
        ["flags"] => {
            everyone(shared).iter().for_each(|line| say(line));
            return;
        }
        ["flags", player] => theirs(shared, player),
        ["clear", player] => clear(shared, player, None),
        ["clear", player, category] => clear(shared, player, Some(category)),
        ["exempt", player, what] => exempt(shared, (player, what), None),
        ["exempt", player, what, seconds] => exempt(shared, (player, what), Some(seconds)),
        _ => Err(USAGE.to_owned()),
    };
    match answer {
        Ok(text) => done(&text),
        Err(why) => fail(&why),
    }
}

/// How the anti-cheat stands.
pub(super) fn standing(shared: &Hub) -> Vec<String> {
    let counts = shared.guard.feed.counts();
    let mode = match shared.guard_rules().live {
        true => "live: what it says raises flags",
        false => "record: what it says is recorded and raises no flags",
    };
    let mut lines = vec![
        format!("  {}", shared.guard.describe()),
        format!("  mode        {mode}"),
        format!(
            "  told        {} records, {} lost to a full queue",
            counts.taken, counts.dropped
        ),
        format!("  flags       {}", shared.guard.flags().everyone().len()),
    ];
    if let Some(accounts) = shared.accounts.get() {
        let here = accounts.door.lines(&shared.playing_accounts());
        lines.extend(here.into_iter().map(|line| format!("  {line}")));
    }
    let holds = shared.guard.holds();
    for (resource, count) in holds.counts() {
        let by = resource.unwrap_or("the console");
        lines.push(format!("  exemptions  {count} by {by}"));
    }
    lines
}

/// Who `player` names: someone here by their id, or an account.
fn who(shared: &Hub, player: &str) -> Result<Who, String> {
    if let Some(account) = player.strip_prefix(ACCOUNT) {
        let account = account.parse().map(Who::Account);
        return account.map_err(|_| format!("{account} is no account's number", account = player));
    }
    player
        .parse()
        .ok()
        .and_then(|seat| shared.flagged_as(seat))
        .ok_or_else(|| {
            format!("there is no player {player} here; name an account as {ACCOUNT}<number>")
        })
}

/// Everyone who has a flag.
fn everyone(shared: &Hub) -> Vec<String> {
    let flags = shared.guard.flags().everyone();
    if flags.is_empty() {
        return vec!["  nobody has a flag".to_owned()];
    }
    flags
        .into_iter()
        .map(|(who, category, flag)| {
            let who = match who {
                Who::Account(account) => format!("{ACCOUNT}{account}"),
                Who::Seat(seat) => format!("player {seat}"),
            };
            format!("  {who}  {} {}", category_word(category), flag.state.word())
        })
        .collect()
}

fn theirs(shared: &Hub, player: &str) -> Result<String, String> {
    let flags = shared.flags_of(who(shared, player)?);
    if flags.is_empty() {
        return Ok(format!("{player} has no flag"));
    }
    let flags: Vec<String> = flags
        .into_iter()
        .map(|(category, state)| format!("{category} {state}"))
        .collect();
    Ok(format!("{player}: {}", flags.join(", ")))
}

fn clear(shared: &Hub, player: &str, category: Option<&str>) -> Result<String, String> {
    let category = category
        .map(|word| {
            category_named(word).ok_or_else(|| {
                let words: Vec<&str> = Category::ALL.iter().map(|c| category_word(*c)).collect();
                format!("{word} is no category: {}", words.join(", "))
            })
        })
        .transpose()?;
    match shared.clear_flags(who(shared, player)?, category) {
        0 => Err(format!("{player} has no such flag")),
        cleared => Ok(format!(
            "{cleared} flag{} of {player} cleared; a ban is lifted with unban",
            if cleared == 1 { "" } else { "s" }
        )),
    }
}

fn exempt(
    shared: &Hub,
    (player, word): (&str, &str),
    seconds: Option<&str>,
) -> Result<String, String> {
    let what =
        What::named(word).ok_or_else(|| format!("{word} is none of {}", What::WORDS.join(", ")))?;
    let lasts = seconds
        .map(|seconds| seconds.parse().map(Duration::from_secs))
        .transpose()
        .map_err(|_| "the seconds must be a whole number".to_owned())?;
    let seat = player
        .parse()
        .map_err(|_| format!("{player} is no player's id"))?;
    match shared.exempt((seat, what), None, lasts) {
        Ok(_) => Ok(format!("player {player} may do this now: {word}")),
        Err("limit") => Err("there are as many exemptions as the server keeps".to_owned()),
        Err(_) => Err(format!("there is no player {player} here")),
    }
}
