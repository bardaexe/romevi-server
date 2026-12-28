// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's mods on a launcher's line, and the check that a player who joins has them.

use romevi_mods::listing::page;
use romevi_session::Error;
use serde_json::{Value, json};

use crate::app::Hub;

impl Hub {
    /// What `open` says of the mods.
    pub(super) fn mods_summary(&self) -> Value {
        let set = self.mods.set();
        json!({
            "count": set.mods.len(),
            "mark": set.mark,
            "programs": set.programs(),
            "bytes": set.bytes(),
        })
    }

    /// `mods`: the page of the list that starts `at` a place, and where the next one starts.
    pub(super) fn mods_from(&self, request: &Value) -> Value {
        let set = self.mods.set();
        let at = request["at"].as_u64().unwrap_or(0);
        let rows = set.rows();
        let (page, next) = page(&rows, usize::try_from(at).unwrap_or(usize::MAX));
        json!({ "mark": set.mark, "mods": page, "next": next })
    }

    /// `mods-ready`: the launcher of the lease `token` has every mod of the set it names; not
    /// this server's when the owner changed it meanwhile.
    pub(super) fn mods_ready(&self, token: &str, request: &Value) -> Result<Value, Error> {
        let set = self.mods.set();
        if request["mark"].as_str() != Some(&set.mark) {
            return Ok(json!({ "ready": false, "mark": set.mark }));
        }
        self.launchers.mods_ready(token, &set.mark)?;
        Ok(json!({ "ready": true }))
    }

    /// `mods-crashed`: the player's game closed right after loading a mod. Its owner hears it
    /// once enough different players said so.
    pub(super) fn mod_crashed(&self, request: &Value, profile: Option<u64>) -> Value {
        let sha256 = request["sha256"].as_str().unwrap_or_default();
        if let Some(name) = self.mods.crashed(sha256, profile) {
            error!(
                "mods",
                "the games of several players closed right after loading {name}: take it out of \
                 mods.toml, or write another version there, and restart the server"
            );
        }
        json!({ "heard": true })
    }

    /// Whether a player with this launcher lease may join as far as the mods go. A development
    /// server's bots have no launcher and no game: nothing of theirs could load a mod.
    pub(crate) fn check_mods(&self, lease: Option<&str>) -> Result<(), Error> {
        if lease.is_none() && !self.requires_launcher() {
            return Ok(());
        }
        let ready = lease.and_then(|lease| self.launchers.mods_of(lease));
        match self.mods.refuses(ready.as_deref()) {
            Some(why) => Err(Error::Refused(why)),
            None => Ok(()),
        }
    }
}
