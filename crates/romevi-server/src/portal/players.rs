// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portal's answers to who the arriving players are (`crate::identity::auth::asking`). A server with
//! a license asks `POST /api/v1/game/players`; the portal answers for those of the accounts that are on
//! this server now. A server without one (at home, in development) reads the same three fields from the
//! portal's page of each account ([`PublicProfiles`]).

use serde_json::{Value, json};

use super::client::{Portal, PortalError};
use crate::identity::auth::asking::{Found, PATIENCE, Source};
use crate::identity::auth::names::{Proved, from_portal};

/// The form of an account id, a UUID: its length, and where its dashes are.
const UUID_LEN: usize = 36;
const UUID_DASHES: [usize; 4] = [8, 13, 18, 23];

/// Whether `account` has the form of the portal's ids: one that has not would fail the whole request.
fn is_account(account: &str) -> bool {
    account.len() == UUID_LEN
        && account.bytes().enumerate().all(|(at, byte)| {
            if UUID_DASHES.contains(&at) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

/// The players in an answer of `/game/players`; one that is not whole is left out.
fn players(reply: &Value) -> Found {
    let entries = reply["players"].as_array().into_iter().flatten();
    entries
        .filter_map(|entry| {
            let account = entry["account"].as_str()?.to_owned();
            Some((account, from_portal(entry, "picture")?))
        })
        .collect()
}

impl Source for Portal {
    fn names(&self, accounts: &[String]) -> Result<Found, String> {
        let accounts: Vec<&String> = accounts.iter().filter(|id| is_account(id)).collect();
        if accounts.is_empty() {
            return Ok(Found::new());
        }
        let body = json!({ "instance_id": self.instance(), "accounts": accounts });
        self.post_json("/api/v1/game/players", &body)
            .map(|reply| players(&reply))
            .map_err(|error| error.to_string())
    }
}

/// The portal's page of each account, which anybody may read: for a server without a license.
pub struct PublicProfiles {
    agent: ureq::Agent,
    /// The portal's address, without a slash at its end.
    portal: String,
}

impl PublicProfiles {
    pub fn of(portal: &str) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(PATIENCE))
            .http_status_as_error(false)
            .max_redirects(0)
            .user_agent(concat!("romevi-server/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self {
            agent,
            portal: portal.trim().trim_end_matches('/').to_owned(),
        }
    }
}

/// An account's page as `/game/players` would say it: its picture is a path on `portal`.
fn from_page(portal: &str, mut page: Value) -> Option<Proved> {
    let picture = page["avatar_url"].as_str().map(|path| {
        if path.starts_with('/') {
            format!("{portal}{path}")
        } else {
            path.to_owned()
        }
    });
    page["avatar_url"] = picture.into();
    from_portal(&page, "avatar_url")
}

impl Source for PublicProfiles {
    fn names(&self, accounts: &[String]) -> Result<Found, String> {
        let mut found = Found::new();
        for account in accounts.iter().filter(|id| is_account(id)) {
            let url = format!("{}/api/v1/users/{account}", self.portal);
            let page = match super::client::reply(self.agent.get(&url).call()) {
                Ok(page) => page,
                Err(PortalError::Refused { status: 404, .. }) => continue,
                Err(error) => return Err(error.to_string()),
            };
            found.extend(from_page(&self.portal, page).map(|names| (account.clone(), names)));
        }
        Ok(found)
    }
}

#[cfg(test)]
#[path = "players_tests.rs"]
mod tests;
