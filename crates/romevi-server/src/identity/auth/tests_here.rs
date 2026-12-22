// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Sessions of ROME VI's own tests. The portal signs `project_test` into the join ticket of a
//! developer for a server made for such tests, and names that server (`server`, its portal id).
//! Such a session is not recorded. Nothing else makes one: no setting, no word of the launcher
//! or the game, and a ticket that names another server says nothing here.

use std::collections::BTreeMap;
use std::sync::Mutex;

/// The accounts whose last sign-in was for a test session, with the server its ticket names.
/// In memory only: a ticket is good for one sign-in, and an unknown account's session is an
/// ordinary one.
#[derive(Default)]
pub(crate) struct Tests(Mutex<BTreeMap<String, String>>);

impl Tests {
    /// `account` signed in with a ticket for a test on `server` (none: an ordinary one).
    pub(crate) fn signed_in(&self, account: &str, server: Option<String>) {
        let mut tests = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match server {
            Some(server) => tests.insert(account.to_owned(), server),
            None => tests.remove(account),
        };
    }

    /// The server `account`'s test session is on, as its ticket names it.
    pub(crate) fn server_of(&self, account: &str) -> Option<String> {
        let tests = self.0.lock().unwrap_or_else(|e| e.into_inner());
        tests.get(account).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::super::portal::testing;
    use super::*;
    use serde_json::json;

    #[test]
    fn the_last_sign_in_decides() {
        let tests = Tests::default();
        tests.signed_in("a", Some("here".into()));
        assert_eq!(tests.server_of("a").as_deref(), Some("here"));
        assert_eq!(tests.server_of("b"), None);
        tests.signed_in("a", None);
        assert_eq!(tests.server_of("a"), None);
    }

    #[test]
    fn only_a_signed_true_that_names_a_server_makes_a_test() {
        let audience = "aa".repeat(32);
        let read = |jti: &str, claims: serde_json::Value| {
            let mut all = testing::claims(&audience, 1000, jti);
            for (name, value) in claims.as_object().unwrap() {
                all[name] = value.clone();
            }
            testing::keys()
                .verify(&testing::ticket(&all), &audience, None, 1000)
                .unwrap()
                .test_on
        };
        let named = json!({ "project_test": true, "server": "s1" });
        assert_eq!(read("1", named).as_deref(), Some("s1"));
        assert_eq!(read("2", json!({ "project_test": true })), None);
        assert_eq!(read("3", json!({ "server": "s1" })), None);
        let word = json!({ "project_test": "true", "server": "s1" });
        assert_eq!(read("4", word), None);
    }
}
