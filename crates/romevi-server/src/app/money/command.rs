// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The console's `money`, which players allowed `command.money` may run too.
use crate::app::Hub;
use crate::world::money::{Balances, Cause, Change, MAX, Purse, Refusal, account_key, dollars};

const USAGE: &str = "use money <player> or money <player> cash|bank set|add|remove <amount>";

/// What `money` answers while the server keeps no money.
const OFF: &str = "Money is off on this server (set money_enabled on).";

/// `money <player> [cash|bank set|add|remove <amount>]`, as the console or a player allowed
/// `command.money` typed it (without the name), `by` whom (for the log): what to show, or why
/// not.
pub(crate) fn command(shared: &Hub, args: &[&str], by: &str) -> Result<String, String> {
    if !shared.money_settings().enabled {
        return Err(OFF.to_owned());
    }
    let player = args
        .first()
        .and_then(|id| id.parse::<u64>().ok())
        .ok_or(USAGE)?;
    let (name, account) = {
        let lobby = shared.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let id = romevi_session::PlayerId::new(player);
        let seat = lobby
            .seats
            .get(&id)
            .filter(|seat| seat.left.is_none())
            .ok_or_else(|| format!("no player {player} is connected"))?;
        (lobby.name(id), seat.account.clone())
    };
    let who = format!("{name} · #{player}");
    let key = account
        .as_deref()
        .and_then(account_key)
        .ok_or_else(|| format!("{who} has no portal account, so no money"))?;
    let start = shared.money_settings().start;
    let store = shared.money();
    match args[1..] {
        [] => {
            let balances = store
                .seen(key, start)
                .map_err(|_| "the money database failed; the log says why".to_owned())?;
            Ok(format!(
                "{who}: cash {} · bank {}",
                dollars(balances.cash),
                dollars(balances.bank)
            ))
        }
        [purse, action, amount] => change(shared, (key, start), &who, (purse, action, amount), by),
        _ => Err(USAGE.to_owned()),
    }
}

/// `money <player> cash|bank set|add|remove <amount>`: the change made, or why not.
fn change(
    shared: &Hub,
    (key, start): (&str, Balances),
    who: &str,
    (purse, action, amount): (&str, &str, &str),
    by: &str,
) -> Result<String, String> {
    let purse = Purse::parse(purse).ok_or(USAGE)?;
    let amount = amount
        .parse::<i64>()
        .ok()
        .filter(|n| *n >= 0)
        .ok_or_else(|| format!("the amount is a whole number, 0 to {}", dollars(MAX)))?;
    // Past the limit it is refused as the change it is.
    let amount = amount.min(MAX + 1);
    let change = match action.to_ascii_lowercase().as_str() {
        "set" => Change::Set(purse, amount),
        "add" => Change::Add(purse, amount),
        "remove" => Change::Remove(purse, amount),
        _ => return Err(USAGE.to_owned()),
    };
    let what = purse.name();
    let store = shared.money();
    match shared.change_money(key, Some(start), change, Cause::Console) {
        Ok((old, new)) => {
            info!(
                "money",
                "{who}: {what} {} → {} by {by}",
                dollars(old.of(purse)),
                dollars(new.of(purse))
            );
            Ok(format!(
                "{who}: {what} {} (was {})",
                dollars(new.of(purse)),
                dollars(old.of(purse))
            ))
        }
        Err(Refusal::NotEnough) => Err(format!(
            "{who} has only {} {what}; nothing was taken",
            dollars(
                store
                    .balances(key)
                    .ok()
                    .flatten()
                    .unwrap_or_default()
                    .of(purse)
            )
        )),
        Err(Refusal::Limit) => Err(format!(
            "a balance holds at most {}; nothing changed",
            dollars(MAX)
        )),
        Err(_) => Err("the money database failed; the log says why".to_owned()),
    }
}
