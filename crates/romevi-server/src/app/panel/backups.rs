// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The orders about backups.
use super::parts::{Parts, not_here};
use crate::panel::order::{Order, Outcome, Refusal};
use crate::panel::pieces::piece;

pub(super) fn answer(parts: &Parts, order: &Order) -> Outcome {
    let Some(backups) = &parts.backups else {
        return Err(not_here("backups"));
    };
    match order.kind.as_str() {
        "backups.list" => backups.list(),
        "backups.make" => backups.make(order.args["note"].as_str().unwrap_or_default()),
        "backups.remove" => backups.remove(order.text("name")?),
        "backups.restore" => backups.restore(order.text("name")?),
        "backups.cancel" => backups.cancel(),
        "backups.read" => piece(&backups.path(order.text("name")?)?, order.number("at")?),
        _ => Err(Refusal::unavailable("this server does not know that order")),
    }
}
