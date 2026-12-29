// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! secrets.toml from the portal: which secrets are set, and a new value for one. A value is never
//! read out, logged or kept elsewhere, and the license key is written on the server's machine only.
use std::fs;

use serde_json::{Value, json};

use super::edit;
use super::folder::{Folder, alone, control_kept, replace};
use super::order::Refusal;
use crate::config::{SECRETS_FILE, typed};

/// The table of the resources' own secrets.
const VARIABLES: &str = "variables";
/// The license key's place.
const LICENSE: (&str, &str) = ("server", "license_key");
/// The table of the other way to control the server.
const RCON: &str = "rcon";
/// The longest secret taken, in bytes.
const MAX_SECRET: usize = 4096;

fn text(folder: &Folder) -> Result<String, Refusal> {
    match fs::read_to_string(folder.root().join(SECRETS_FILE)) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error.into()),
    }
}

/// Every secret's place and whether it is set.
pub(crate) fn list(folder: &Folder) -> Result<Value, Refusal> {
    let keys = edit::keys(&text(folder)?)
        .map_err(|_| Refusal::failed(format!("{SECRETS_FILE} is not TOML now")))?;
    let secrets: Vec<Value> = keys
        .into_iter()
        .map(|(table, key, set)| {
            let locked = (table.as_str(), key.as_str()) == LICENSE || table == RCON;
            json!({ "table": table, "key": key, "set": set, "locked": locked })
        })
        .collect();
    Ok(json!({ "secrets": secrets }))
}

/// Gives the secret `key` of `[table]` a new `value`, as `who` asked; it counts from the next start.
pub(crate) fn set(
    folder: &Folder,
    who: &str,
    (table, key): (&str, &str),
    value: &str,
) -> Result<(), Refusal> {
    let _alone = alone();
    if (table, key) == LICENSE {
        return Err(Refusal::forbidden(
            "the license key is written in secrets.toml on the server's machine only",
        ));
    }
    if table == RCON {
        return Err(control_kept());
    }
    if value.len() > MAX_SECRET || key.is_empty() {
        return Err(Refusal::bad("that is no secret this server can keep"));
    }
    let before = text(folder)?;
    let known = edit::keys(&before).is_ok_and(|keys| {
        keys.iter()
            .any(|(t, k, _)| (t.as_str(), k.as_str()) == (table, key))
    });
    if table != VARIABLES && !known {
        return Err(Refusal::missing(format!(
            "{SECRETS_FILE} has no {table}.{key}"
        )));
    }
    let after = edit::set(&before, table, key, &typed::string(value))
        .map_err(|_| Refusal::failed(format!("{SECRETS_FILE} is not TOML now")))?;
    let instead = [(SECRETS_FILE.to_owned(), after)];
    // The problems name places and never quote a value.
    if let Some(first) = folder.refused(&instead).first() {
        return Err(Refusal::bad(format!("not saved: {first}")));
    }
    if folder.changes_control(&instead) {
        return Err(control_kept());
    }
    let [(_, after)] = instead;
    replace(&folder.root().join(SECRETS_FILE), after.as_bytes())?;
    info!(
        "setting",
        "{table}.{key} in {SECRETS_FILE} was replaced from the portal by {who}"
    );
    Ok(())
}
