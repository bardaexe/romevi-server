// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The names a join ticket proves: the part of a player's ROME VI profile every server gets.
//!
//! A player's username, nickname and picture are always shared with the servers they play on:
//! the player cannot refuse them (`player:GetProfile` answers them without asking). The portal
//! signs the username (`preferred_username`, else `name`) and the nickname into every join
//! ticket, and the picture's address (`picture`) when it puts one there. The server keeps the
//! names of the accounts that signed in since it started ([`Names`]), in memory only, so a
//! script's call is answered from them.

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde_json::Value;

use super::portal::Account;
use super::tests_here::Tests;

/// The most accounts whose names are kept; past it, the first ones kept go.
const MAX_KEPT: usize = 4096;
/// The longest username or nickname taken, in characters.
const MAX_NAME: usize = 100;
/// The longest picture address taken, in bytes.
const MAX_AVATAR: usize = 2048;

/// The public part of a profile a ticket proved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Proved {
    /// The portal username.
    pub username: String,
    /// The nickname the player chose; `''` when they chose none.
    pub nickname: String,
    /// An `https://` address of their picture, when the ticket carries one.
    pub avatar: Option<String>,
}

/// Text without control characters, 1 to `max` characters long.
fn plain(text: &str, max: usize) -> bool {
    !text.is_empty() && text.chars().count() <= max && !text.chars().any(char::is_control)
}

/// A name of the portal's as this server uses it: the game reads its own marks between two `~`
/// (`~b~`, a key's picture), so each is a `-`, as in a notice, and scripts can put the name in a text.
pub(crate) fn unmarked(name: &str) -> String {
    name.replace('~', "-")
}

/// What a ticket's `claims` prove; none without a username.
pub(crate) fn proved(claims: &Value) -> Option<Proved> {
    let username = ["preferred_username", "name"]
        .iter()
        .find_map(|claim| claims[*claim].as_str().filter(|s| plain(s, MAX_NAME)))?;
    let nickname = claims["nickname"]
        .as_str()
        .filter(|s| plain(s, MAX_NAME))
        .unwrap_or_default();
    let avatar = claims["picture"]
        .as_str()
        .filter(|s| s.starts_with("https://") && s.len() <= MAX_AVATAR && plain(s, MAX_AVATAR))
        .map(str::to_owned);
    Some(Proved {
        username: unmarked(username),
        nickname: unmarked(nickname),
        avatar,
    })
}

impl Proved {
    /// The values of `fields` this holds, by field name: the username, the nickname, and the
    /// picture when it is known.
    pub fn values(&self, fields: &[String]) -> serde_json::Map<String, Value> {
        fields
            .iter()
            .filter_map(|field| {
                let value = match field.as_str() {
                    "username" => self.username.clone(),
                    "nickname" => self.nickname.clone(),
                    "avatar" => self.avatar.clone()?,
                    _ => return None,
                };
                Some((field.clone(), Value::String(value)))
            })
            .collect()
    }
}

/// The names of the accounts that signed in, by account id.
#[derive(Default)]
pub struct Names {
    kept: Mutex<(BTreeMap<String, Proved>, Vec<String>)>,
    /// Those of them whose session is one of ROME VI's own tests.
    pub(crate) tests: Tests,
}

impl Names {
    /// `account` signed in: the names its ticket proved, and whether it is here for a test.
    pub(crate) fn signed_in(&self, account: &Account) {
        if let Some(proved) = account.proved.clone() {
            self.keep(&account.id, proved);
        }
        self.tests.signed_in(&account.id, account.test_on.clone());
    }

    /// Account `account` signed in, proving `proved`.
    pub(crate) fn keep(&self, account: &str, proved: Proved) {
        let Ok(mut kept) = self.kept.lock() else {
            return;
        };
        let (by_account, order) = &mut *kept;
        if by_account.insert(account.to_owned(), proved).is_none() {
            order.push(account.to_owned());
        }
        while order.len() > MAX_KEPT {
            let first = order.remove(0);
            by_account.remove(&first);
        }
    }

    /// What account `account` proved when it signed in last, if it did since the start.
    pub fn of(&self, account: &str) -> Option<Proved> {
        self.kept.lock().ok()?.0.get(account).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_ticket_proves_the_username_the_nickname_and_a_safe_picture() {
        let claims = json!({ "name": "autumn", "nickname": "Autumn Leaf",
            "picture": "https://portal.example/a/1.png" });
        let first = proved(&claims).unwrap();
        assert_eq!(first.username, "autumn");
        assert_eq!(first.nickname, "Autumn Leaf");
        assert_eq!(
            first.avatar.as_deref(),
            Some("https://portal.example/a/1.png")
        );
        // A preferred username comes first; a picture that is not https is not taken.
        let claims = json!({ "preferred_username": "leaf", "name": "Leaf L.",
            "picture": "http://portal.example/a.png" });
        let second = proved(&claims).unwrap();
        assert_eq!(
            (second.username.as_str(), second.nickname.as_str()),
            ("leaf", "")
        );
        assert_eq!(second.avatar, None);
        assert!(proved(&json!({ "nickname": "x" })).is_none());
    }

    #[test]
    fn a_name_brings_no_marks_of_the_game() {
        let claims = json!({ "name": "leaf", "nickname": "~b~Leaf ~INPUT_SPRINT~ ~" });
        assert_eq!(
            proved(&claims).unwrap().nickname,
            "-b-Leaf -INPUT_SPRINT- -"
        );
    }

    #[test]
    fn the_values_asked_for_come_from_what_was_proved() {
        let proved = Proved {
            username: "autumn".into(),
            nickname: String::new(),
            avatar: None,
        };
        let fields = ["avatar", "username", "nickname", "email"].map(String::from);
        assert_eq!(
            Value::Object(proved.values(&fields)),
            json!({ "username": "autumn", "nickname": "" })
        );
    }

    #[test]
    fn the_names_kept_are_the_latest_and_bounded() {
        let names = Names::default();
        let named = |username: &str| Proved {
            username: username.into(),
            ..Proved::default()
        };
        names.keep("a", named("one"));
        names.keep("a", named("two"));
        assert_eq!(names.of("a").unwrap().username, "two");
        for n in 0..MAX_KEPT {
            names.keep(&format!("b{n}"), named("b"));
        }
        assert!(names.of("a").is_none(), "the first one kept went");
        assert!(names.of("b0").is_some());
    }
}
