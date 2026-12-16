// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Commands about who is on the server and who may run admin commands.
use super::super::paint::{DIM, YELLOW, done, fail, heading, paint, say};
use crate::app::Hub;
use romevi_script::ace;
use std::sync::atomic::Ordering;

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
            "  {:>3}  {name:<20}{admin}{state}{bucket}{account}",
            id.get()
        ));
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
        && account.len() <= 64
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
