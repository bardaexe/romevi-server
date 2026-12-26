// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The part of a player's ROME VI profile every server gets: their username, nickname and picture. The
//! player cannot refuse them (`player:GetProfile` answers them without asking).
//!
//! The portal says them, asked by the server itself while the player signs in
//! (`super::asking`), never the player's PC. Every one goes through [`from_portal`]. The
//! server keeps those of the accounts that signed in since it started ([`Names`]), so a script's call
//! is answered from them, and the profile store keeps them for a sign-in while the portal is down.

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::portal::Account;
use super::tests_here::Tests;

/// The most accounts whose names are kept; past it, the first ones kept go.
const MAX_KEPT: usize = 4096;
/// The longest username or nickname taken, in characters.
const MAX_NAME: usize = 100;
/// The longest picture address taken, in bytes.
const MAX_AVATAR: usize = 2048;

/// The public part of a profile, as the portal said it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proved {
    /// The portal username.
    pub username: String,
    /// The nickname the player chose; `''` when they chose none.
    pub nickname: String,
    /// An `https://` address of their picture; none when they have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
}

/// Text without control characters, 1 to `max` characters long.
fn plain(text: &str, max: usize) -> bool {
    !text.is_empty() && text.chars().count() <= max && !text.chars().any(char::is_control)
}

/// A name of the portal's as this server uses it: the game reads its own marks between two `~`
/// (`~b~`, a key's picture), so each is a `-`, as in a notice, and scripts can put the name in a text.
fn unmarked(name: &str) -> String {
    name.replace('~', "-")
}

/// The names in `said`, an answer of the portal's whose picture is in its field `picture`: the one way a
/// name of the portal's comes in. None without a username that can be shown.
pub(crate) fn from_portal(said: &Value, picture: &str) -> Option<Proved> {
    let name = |field: &str| said[field].as_str().filter(|name| plain(name, MAX_NAME));
    let avatar = said[picture]
        .as_str()
        .filter(|s| s.starts_with("https://") && s.len() <= MAX_AVATAR && plain(s, MAX_AVATAR))
        .map(str::to_owned);
    Some(Proved {
        username: unmarked(name("username")?),
        nickname: unmarked(name("nickname").unwrap_or_default()),
        avatar,
    })
}

impl Proved {
    /// The name the player is shown by, before the server's own rules: the nickname, else the username.
    pub fn display(&self) -> &str {
        if self.nickname.trim().is_empty() {
            &self.username
        } else {
            &self.nickname
        }
    }

    /// The values of `fields` this holds, by field name: the username, the nickname and the picture,
    /// each `''` when there is none.
    pub fn values(&self, fields: &[String]) -> serde_json::Map<String, Value> {
        fields
            .iter()
            .filter_map(|field| {
                let value = match field.as_str() {
                    "username" => self.username.clone(),
                    "nickname" => self.nickname.clone(),
                    "avatar" => self.avatar.clone().unwrap_or_default(),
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
    /// `account` signed in: its names, when the portal ever said them here, and whether it is here for a
    /// test.
    pub(crate) fn signed_in(&self, account: &Account, names: Option<Proved>) {
        if let Some(names) = names {
            self.keep(&account.id, names);
        }
        self.tests.signed_in(&account.id, account.test_on.clone());
    }

    /// Account `account` signed in with the names `proved`.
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

    /// The names of account `account` when it signed in last, if it did since the start.
    pub fn of(&self, account: &str) -> Option<Proved> {
        self.kept.lock().ok()?.0.get(account).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_portals_answer_gives_the_username_the_nickname_and_a_safe_picture() {
        let said = json!({ "username": "autumn", "nickname": "Autumn Leaf",
            "picture": "https://portal.example/a/1.png" });
        let first = from_portal(&said, "picture").unwrap();
        assert_eq!(
            (first.username.as_str(), first.display()),
            ("autumn", "Autumn Leaf")
        );
        assert_eq!(
            first.avatar.as_deref(),
            Some("https://portal.example/a/1.png")
        );
        let said = json!({ "username": "leaf", "nickname": "a\nb", "picture": "http://portal.example/a.png" });
        let second = from_portal(&said, "picture").unwrap();
        assert_eq!((second.nickname.as_str(), second.display()), ("", "leaf"));
        assert_eq!(second.avatar, None, "not https");
        for nameless in [
            json!({ "nickname": "x" }),
            json!({ "username": "" }),
            json!(null),
        ] {
            assert_eq!(from_portal(&nameless, "picture"), None);
        }
    }

    #[test]
    fn a_name_brings_no_marks_of_the_game() {
        let said = json!({ "username": "~b~leaf", "nickname": "~b~Leaf ~INPUT_SPRINT~ ~" });
        let names = from_portal(&said, "picture").unwrap();
        assert_eq!(names.nickname, "-b-Leaf -INPUT_SPRINT- -");
        assert_eq!(names.username, "-b-leaf");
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
            json!({ "username": "autumn", "nickname": "", "avatar": "" })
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
