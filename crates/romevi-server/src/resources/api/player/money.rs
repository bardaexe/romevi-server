// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The money primitives of `Player` and its money hooks.
use super::hook;
use crate::world::money::Answer;
use romevi_script::{Runtime, mlua};
use serde_json::{Value, json};
use std::sync::{Arc, Weak};

/// The money of portal accounts (`crate::world::money`), each named as `player.Account` gives it:
/// `P.money(account)` its cash and bank (nothing when the server never saw it),
/// `P.playerMoney(account)` a player's (their start amounts the first time), and
/// `P.changeMoney(account, change, purse, amount, second, player)` (`change` `'set'`, `'add'`,
/// `'remove'` of `purse`, `'deposit'`, `'withdraw'`, or `'both'` to `amount` and `second`;
/// `player` when the account is a player's, which starts at the start amounts): `true`, or
/// `false` and a reason. A reason `'storage'` is the database failing, `'unsupported'` the
/// server keeping no money (`set money_enabled off`: no balance is read or changed), which
/// `P.moneyEnabled()` tells. Only with the server's world.
pub(super) fn money(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: Option<&Weak<crate::app::Hub>>,
) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let hub = world.clone();
    primitives.set(
        "moneyEnabled",
        lua.create_function(move |_, ()| {
            Ok(hub
                .upgrade()
                .is_some_and(|shared| shared.money_settings().enabled))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "money",
        lua.create_function(move |_, account: String| {
            let (shared, key) = match money_account(&hub, &account) {
                Ok(found) => found,
                Err(why) => return Ok((None, None, Some(why))),
            };
            Ok(match shared.money().balances(&key) {
                Ok(Some(balances)) => (Some(balances.cash), Some(balances.bank), None),
                Ok(None) => (None, None, None),
                Err(why) => (None, None, Some(why.word())),
            })
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "playerMoney",
        lua.create_function(move |_, account: String| {
            let (shared, key) = match money_account(&hub, &account) {
                Ok(found) => found,
                Err(why) => return Ok((None, None, Some(why))),
            };
            let start = shared.money_settings().start;
            Ok(match shared.money().seen(&key, start) {
                Ok(balances) => (Some(balances.cash), Some(balances.bank), None),
                Err(why) => (None, None, Some(why.word())),
            })
        })?,
    )?;
    change_money(lua, primitives, world)
}

/// The server and the account's key, or the reason there are none (`unsupported` while the
/// server keeps no money).
fn money_account(
    hub: &Weak<crate::app::Hub>,
    account: &str,
) -> Result<(Arc<crate::app::Hub>, String), &'static str> {
    let shared = hub.upgrade().ok_or("gone")?;
    if !shared.money_settings().enabled {
        return Err(crate::world::money::Refusal::Unsupported.word());
    }
    let key = crate::world::money::account_key(account)
        .ok_or("gone")?
        .to_owned();
    Ok((shared, key))
}

/// `P.changeMoney(account, change, purse, amount, second, player)`.
fn change_money(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: &Weak<crate::app::Hub>,
) -> mlua::Result<()> {
    use crate::world::money::{Cause, Purse};
    let hub = world.clone();
    primitives.set(
        "changeMoney",
        lua.create_function(
            move |_,
                  (account, change, purse, amount, second, player): (
                String,
                String,
                Option<String>,
                i64,
                Option<i64>,
                bool,
            )| {
                let (shared, key) = match money_account(&hub, &account) {
                    Ok(found) => found,
                    Err(why) => return Ok((false, Some(why))),
                };
                let purse = purse.as_deref().and_then(Purse::parse);
                let change = money_change_of(&change, purse, amount, second)?;
                let start = player.then(|| shared.money_settings().start);
                Ok(
                    match shared.change_money(&key, start, change, Cause::Script) {
                        Ok(_) => (true, None),
                        Err(why) => (false, Some(why.word())),
                    },
                )
            },
        )?,
    )
}

/// The change `P.changeMoney` names.
fn money_change_of(
    change: &str,
    purse: Option<crate::world::money::Purse>,
    amount: i64,
    second: Option<i64>,
) -> mlua::Result<crate::world::money::Change> {
    use crate::world::money::{Balances, Change};
    Ok(match (change, purse) {
        ("set", Some(purse)) => Change::Set(purse, amount),
        ("add", Some(purse)) => Change::Add(purse, amount),
        ("remove", Some(purse)) => Change::Remove(purse, amount),
        ("deposit", _) => Change::Deposit(amount),
        ("withdraw", _) => Change::Withdraw(amount),
        ("both", _) => Change::Both(Balances {
            cash: amount,
            bank: second.unwrap_or(0),
        }),
        _ => return Err(mlua::Error::runtime("changeMoney: no such change")),
    })
}

/// What `Player.OnMoneyChanged` and `Player.OnMoneyChanging` hand over about one balance.
fn money_change(
    purse: crate::world::money::Purse,
    old: i64,
    new: i64,
    cause: crate::world::money::Cause,
) -> Value {
    json!({ "account": purse.name(), "old": old, "new": new, "cause": cause.name() })
}

/// `Player.OnMoneyChanged`: a balance of `player`'s account changed.
pub(in crate::resources) fn money_changed(
    runtime: &mut Runtime,
    player: u64,
    changed: &crate::world::money::Changed,
) {
    hook(
        runtime,
        "Player.OnMoneyChanged",
        &[
            json!(player),
            money_change(changed.purse, changed.old, changed.new, changed.cause),
        ],
    );
}

/// `Player.OnMoneyChanging`, once for each balance that goes from `old` to `new`: whether a
/// handler refused, and whether one agreed. Every handler runs, also after one refused. `event` is
/// the street event the cash is from.
pub(in crate::resources) fn money_asked(
    runtime: &mut Runtime,
    proposal: &crate::world::money::Proposal,
    (old, new): (crate::world::money::Balances, crate::world::money::Balances),
    event: Option<&crate::app::events::Named>,
) -> Answer {
    let mut answer = Answer::SILENT;
    for purse in [
        crate::world::money::Purse::Cash,
        crate::world::money::Purse::Bank,
    ] {
        if old.of(purse) != new.of(purse) {
            let mut change = money_change(purse, old.of(purse), new.of(purse), proposal.cause);
            if let Some(event) = event {
                change["event"] = crate::resources::api::worldevent::described(event);
            }
            let args = [json!(proposal.player), change];
            let said = runtime.ask("Player.OnMoneyChanging", &args);
            answer.refused |= said.refused;
            answer.agreed |= said.agreed;
        }
    }
    answer
}
