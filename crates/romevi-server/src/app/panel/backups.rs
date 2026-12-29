// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The orders about backups. A backup goes to the browser in pieces, each the answer to an order
//! of its own, so the portal never holds more than one piece and stores none.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::json;

use super::parts::{Backups, Parts, not_here};
use crate::panel::order::{Order, Outcome, Refusal};

/// The bytes of one piece.
pub(super) const PIECE: u64 = 512 * 1024;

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
        "backups.read" => piece(backups.as_ref(), order.text("name")?, order.number("at")?),
        _ => Err(Refusal::unavailable("this server does not know that order")),
    }
}

/// The piece of the backup `name` from byte `at`.
fn piece(backups: &dyn Backups, name: &str, at: u64) -> Outcome {
    let mut file = File::open(backups.path(name)?)?;
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(at))?;
    let mut bytes = Vec::new();
    file.take(PIECE).read_to_end(&mut bytes)?;
    Ok(json!({ "data": BASE64.encode(&bytes), "bytes": bytes.len(), "size": size }))
}
