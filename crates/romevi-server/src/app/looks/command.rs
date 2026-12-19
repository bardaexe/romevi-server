// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The console's `skin_clear`: the skin kept for a player's account, or every kept skin, goes.
//! A player keeps what they look like until they join again.
use super::Store;
use crate::app::Hub;
use crate::world::money::account_key;

const USAGE: &str = "use skin_clear <player id> or skin_clear all";
/// The word that clears every kept look.
const ALL: &str = "all";

/// `skin_clear <player id | all>`, as the console typed it (without the name): what was done,
/// or why not.
pub(crate) fn command(shared: &Hub, args: &[&str]) -> Result<String, String> {
    let [target] = args else {
        return Err(USAGE.to_owned());
    };
    let store = shared.looks();
    if target.eq_ignore_ascii_case(ALL) {
        return clear_all(store);
    }
    let player = target.parse::<u64>().map_err(|_| USAGE.to_owned())?;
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
        .ok_or_else(|| format!("{who} has no portal account, so no kept look"))?;
    match store.clear(key) {
        Ok(true) => {
            info!("player", "{who}: the kept look was removed by the console");
            Ok(format!(
                "{who}: the kept look is removed; they look as they do until they join again"
            ))
        }
        Ok(false) => Ok(format!("{who} has no kept look")),
        Err(_) => Err("the looks database failed; the log says why".to_owned()),
    }
}

fn clear_all(store: &Store) -> Result<String, String> {
    match store.clear_all() {
        Ok(count) => {
            info!(
                "player",
                "every kept look ({count}) was removed by the console"
            );
            Ok(format!(
                "{count} kept look(s) removed; players look as they do until they join again"
            ))
        }
        Err(_) => Err("the looks database failed; the log says why".to_owned()),
    }
}
