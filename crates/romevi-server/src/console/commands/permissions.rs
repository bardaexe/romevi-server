// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Commands about permissions: ACEs and principals, until the server restarts.
use super::super::paint::{DIM, GREEN, RED, done, fail, paint, say};
use crate::app::Hub;
use romevi_script::ace;

/// `add_ace`, `remove_ace`, `add_principal`, `remove_principal`: until the server restarts.
pub(super) fn permission(shared: &Hub, line: &str) {
    let change = match ace::Change::parse(line) {
        Some(Ok(change)) => change,
        Some(Err(why)) => return fail(&why),
        None => return fail("that is not a permission command"),
    };
    let result = shared
        .permissions
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .apply(&change);
    match result {
        Ok(what) => {
            info!("admin", "console: {what}");
            done(&format!(
                "{what} (until the server restarts; put the line in permissions.cfg to keep it)"
            ));
        }
        Err(why) => fail(&why),
    }
}

pub(super) fn list_aces(shared: &Hub) {
    let permissions = shared.permissions.read().unwrap_or_else(|e| e.into_inner());
    for ace in permissions.aces() {
        let decision = if ace.allow {
            paint(GREEN, "allow")
        } else {
            paint(RED, "deny")
        };
        say(&format!(
            "  {:<36} {:<28} {decision}",
            ace.principal, ace.object
        ));
    }
}

pub(super) fn list_principals(shared: &Hub) {
    let permissions = shared.permissions.read().unwrap_or_else(|e| e.into_inner());
    if let Some(owner) = permissions.owner() {
        say(&format!(
            "  {:<36} {}  {}",
            format!("identifier.account:{owner}"),
            ace::ADMINS,
            paint(DIM, "owner (from the license)")
        ));
    }
    let mut any = permissions.owner().is_some();
    for (child, parent) in permissions.links() {
        say(&format!("  {child:<36} {parent}"));
        any = true;
    }
    if !any {
        say(&paint(
            DIM,
            "  None. add_principal <principal> <parent> adds one (add_principal identifier.account:<id> group.admin).",
        ));
    }
}

pub(super) fn test_ace(shared: &Hub, principal: &str, object: &str) {
    if let Err(why) = ace::check_principal(principal).and_then(|()| ace::check_object(object)) {
        return fail(&why);
    }
    let permissions = shared.permissions.read().unwrap_or_else(|e| e.into_inner());
    let principals = [principal.to_owned()];
    let through = permissions
        .expand(&principals)
        .into_iter()
        .collect::<Vec<_>>()
        .join(", ");
    match permissions.decision(&principals, object) {
        Some(true) => done(&format!("{principal} is allowed {object} (as {through})")),
        Some(false) => fail(&format!("{principal} is denied {object} (as {through})")),
        None => fail(&format!(
            "{principal} is not allowed {object}: no ACE mentions it (as {through})"
        )),
    }
}
