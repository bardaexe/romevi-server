// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The orders about backups, and the server's own as those orders use them.
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use super::parts::{self, Parts, not_here};
use crate::app::backups::{Backups, Kind};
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

impl parts::Backups for Arc<Backups> {
    fn list(&self) -> Outcome {
        Ok(json!({ "backups": Backups::list(self)?, "state": self.state() }))
    }

    fn make(&self, note: &str) -> Outcome {
        self.start(Kind::Manual, note)?;
        Ok(json!({}))
    }

    fn remove(&self, name: &str) -> Outcome {
        parts::Backups::path(self, name)?;
        Backups::remove(self, name)?;
        Ok(json!({}))
    }

    fn restore(&self, name: &str) -> Outcome {
        parts::Backups::path(self, name)?;
        self.start_restore(name)?;
        Ok(json!({}))
    }

    fn cancel(&self) -> Outcome {
        Ok(json!({ "was": self.cancel_restore()? }))
    }

    fn path(&self, name: &str) -> Result<PathBuf, Refusal> {
        Backups::path(self, name).map_err(|why| Refusal::missing(format!("{why:#}")))
    }
}
